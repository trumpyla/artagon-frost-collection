//! Shared core policy vocabulary for adaptive builders and planning receipts.
//!
//! All types in this module are `#![no_std]`, allocation-free, `Copy`, and
//! independent of Cargo features (`CR-DEP-1`). Planning receipts are returned
//! alongside or before construction, never stored inside frozen collections,
//! and never implement [`SnapshotValue`](crate::SnapshotValue).

use core::error::Error;
use core::fmt;

/// Optimization objective shared by adaptive policy builders.
///
/// `Balanced` is the default and preserves each family's existing `auto()`
/// selection precedence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OptimizeFor {
    /// Family default precedence.
    #[default]
    Balanced,
    /// Lowest modelled logical retained bytes.
    Footprint,
    /// Lowest modelled query latency.
    Latency,
    /// Lowest modelled construction cost (and retry-free where applicable).
    BuildTime,
}

impl fmt::Display for OptimizeFor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Balanced => f.write_str("balanced"),
            Self::Footprint => f.write_str("footprint"),
            Self::Latency => f.write_str("latency"),
            Self::BuildTime => f.write_str("build-time"),
        }
    }
}

/// Logical retained-byte budget shared across 32-bit and 64-bit targets.
///
/// Uses `u64` rather than `usize` so policy configurations remain portable
/// across target pointer widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryBudget(u64);

impl MemoryBudget {
    /// Unbounded memory budget (`u64::MAX` logical retained bytes).
    pub const UNLIMITED: Self = Self(u64::MAX);

    /// Construct a budget allowing at most `max_retained` logical retained bytes.
    #[inline]
    pub const fn bytes(max_retained: u64) -> Self {
        Self(max_retained)
    }

    /// Return the configured upper bound in logical retained bytes.
    #[inline]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Return whether this budget is [`Self::UNLIMITED`].
    #[inline]
    pub const fn is_unlimited(self) -> bool {
        self.0 == u64::MAX
    }

    /// Return whether `retained` logical bytes fit within this budget.
    #[inline]
    #[allow(clippy::cast_lossless, reason = "const fn cannot call u128::from(u64)")]
    pub const fn admits(self, retained: u128) -> bool {
        retained <= self.0 as u128
    }
}

impl Default for MemoryBudget {
    #[inline]
    fn default() -> Self {
        Self::UNLIMITED
    }
}

impl fmt::Display for MemoryBudget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_unlimited() {
            f.write_str("unlimited")
        } else {
            write!(f, "{} B", self.0)
        }
    }
}

/// Error returned when a requested false-positive rate is non-finite or lies
/// outside the open interval `(0.0, 1.0)`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct InvalidTargetFpr {
    bits: u64,
}

impl InvalidTargetFpr {
    /// Return the rejected floating-point value.
    #[inline]
    pub const fn value(self) -> f64 {
        f64::from_bits(self.bits)
    }

    /// Return the raw IEEE-754 bit pattern of the rejected value.
    #[inline]
    pub const fn to_bits(self) -> u64 {
        self.bits
    }
}

impl fmt::Debug for InvalidTargetFpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvalidTargetFpr")
            .field("value", &self.value())
            .finish()
    }
}

impl fmt::Display for InvalidTargetFpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid target false-positive rate {}: expected finite value in (0.0, 1.0)",
            self.value()
        )
    }
}

impl Error for InvalidTargetFpr {}

/// Validated target false-positive probability strictly inside `(0.0, 1.0)`.
///
/// Stored as canonical IEEE-754 `f64::to_bits()` after rejecting `NaN`,
/// `±∞`, `<= 0.0` (including `-0.0`), and `>= 1.0`. Every representable value
/// in `(0.0, 1.0)` is strictly positive and finite with a unique bit pattern,
/// so derived `Eq`, `Ord`, and `Hash` agree with exact numeric order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetFpr(u64);

impl TargetFpr {
    /// Validate a false-positive probability strictly between `0.0` and `1.0`.
    ///
    /// # Errors
    /// Returns [`InvalidTargetFpr`] if `probability` is `NaN`, infinite,
    /// `<= 0.0`, or `>= 1.0`.
    #[inline]
    pub const fn new(probability: f64) -> Result<Self, InvalidTargetFpr> {
        if probability.is_finite() && probability > 0.0 && probability < 1.0 {
            Ok(Self(probability.to_bits()))
        } else {
            Err(InvalidTargetFpr {
                bits: probability.to_bits(),
            })
        }
    }

    /// Return the validated probability as `f64`.
    #[inline]
    pub const fn get(self) -> f64 {
        f64::from_bits(self.0)
    }

    /// Return the canonical IEEE-754 bit representation.
    #[inline]
    pub const fn to_bits(self) -> u64 {
        self.0
    }
}

impl TryFrom<f64> for TargetFpr {
    type Error = InvalidTargetFpr;

    #[inline]
    fn try_from(probability: f64) -> Result<Self, Self::Error> {
        Self::new(probability)
    }
}

impl fmt::Debug for TargetFpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TargetFpr").field(&self.get()).finish()
    }
}

impl fmt::Display for TargetFpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get())
    }
}

/// Eligibility verdict for one candidate representation inside a plan receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Eligibility {
    /// Candidate satisfies all policy constraints and targets.
    Eligible,
    /// Candidate exceeds the caller's [`MemoryBudget`].
    OverBudget,
    /// Candidate cannot meet a requested accuracy or false-positive target.
    MissesTarget,
    /// Candidate does not support the supplied input characteristics.
    UnsupportedInput,
    /// Candidate cannot represent the input without overflowing or losing fidelity.
    Unrepresentable,
}

impl Eligibility {
    /// Return whether this candidate is eligible for selection.
    #[inline]
    pub const fn is_eligible(self) -> bool {
        matches!(self, Self::Eligible)
    }
}

impl fmt::Display for Eligibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Eligible => f.write_str("eligible"),
            Self::OverBudget => f.write_str("over-budget"),
            Self::MissesTarget => f.write_str("misses-target"),
            Self::UnsupportedInput => f.write_str("unsupported-input"),
            Self::Unrepresentable => f.write_str("unrepresentable"),
        }
    }
}

/// Primary rationale attached to a [`Candidate`] inside a [`SelectionReceipt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PolicyReason {
    /// Explicitly forced by caller policy.
    Forced,
    /// Sole eligible candidate for this input and policy.
    OnlyEligible,
    /// Selected as best under the given [`OptimizeFor`] objective.
    BestFor(OptimizeFor),
    /// Selected by the family's deterministic tie-break order.
    TieBreak,
    /// Rejected because modelled retained bytes exceed the memory budget.
    OverBudget {
        /// Modelled logical retained bytes required by the candidate.
        required_bytes: u128,
        /// Caller-configured budget ceiling in bytes.
        max_bytes: u64,
    },
    /// Decided across a named cardinality crossover threshold.
    Threshold {
        /// Observed input item count.
        len: usize,
        /// Named crossover threshold limit.
        limit: usize,
    },
    /// Preference fell back to a safe always-compiled representation.
    Fallback {
        /// Static diagnostic reason describing why fallback occurred.
        reason: &'static str,
    },
    /// Candidate is ineligible for a family-specific reason.
    Ineligible,
}

impl fmt::Display for PolicyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forced => f.write_str("forced"),
            Self::OnlyEligible => f.write_str("only-eligible"),
            Self::BestFor(objective) => write!(f, "best-for({objective})"),
            Self::TieBreak => f.write_str("tie-break"),
            Self::OverBudget {
                required_bytes,
                max_bytes,
            } => write!(
                f,
                "over-budget(required={required_bytes} B, max={max_bytes} B)"
            ),
            Self::Threshold { len, limit } => write!(f, "threshold(len={len}, limit={limit})"),
            Self::Fallback { reason } => write!(f, "fallback({reason})"),
            Self::Ineligible => f.write_str("ineligible"),
        }
    }
}

/// Compile-time availability of an opt-in backend wrapper reported in advice rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Availability {
    /// Opt-in wrapper is compiled into the active build.
    Compiled,
    /// Opt-in wrapper is currently disabled; enable `feature` to use it.
    FeatureOff {
        /// Exact Cargo feature name activating the wrapper.
        feature: &'static str,
    },
}

impl Availability {
    /// Return whether the opt-in backend wrapper is compiled in.
    #[inline]
    pub const fn is_compiled(self) -> bool {
        matches!(self, Self::Compiled)
    }
}

impl fmt::Display for Availability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compiled => f.write_str("compiled"),
            Self::FeatureOff { feature } => write!(f, "feature-off({feature})"),
        }
    }
}

/// Evaluated native candidate entry recorded in a [`SelectionReceipt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Candidate<R> {
    /// Candidate representation identifier.
    pub repr: R,
    /// Modelled logical retained bytes, or `None` when unpriceable.
    pub price_bytes: Option<u128>,
    /// Eligibility verdict for this candidate.
    pub eligibility: Eligibility,
    /// Primary rationale for selection or rejection.
    pub reason: PolicyReason,
}

impl<R> Candidate<R> {
    /// Construct a candidate evaluation record.
    #[inline]
    pub const fn new(
        repr: R,
        price_bytes: Option<u128>,
        eligibility: Eligibility,
        reason: PolicyReason,
    ) -> Self {
        Self {
            repr,
            price_bytes,
            eligibility,
            reason,
        }
    }

    /// Return whether this candidate is eligible for selection.
    #[inline]
    pub const fn is_eligible(&self) -> bool {
        self.eligibility.is_eligible()
    }
}

impl<R: fmt::Display> fmt::Display for Candidate<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} ({}, price=",
            self.repr, self.eligibility, self.reason
        )?;
        match self.price_bytes {
            Some(bytes) => write!(f, "{bytes} B)"),
            None => f.write_str("n/a)"),
        }
    }
}

/// Fixed-size, allocation-free planning receipt predicting the exact committed
/// native representation of an adaptive policy builder.
///
/// The `model` version is bumped whenever a family's named crossover constants
/// change. Receipts are never stored inside built collections and deliberately
/// do not implement [`SnapshotValue`](crate::SnapshotValue).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SelectionReceipt<B, R, const N: usize> {
    model: u16,
    requested: B,
    objective: OptimizeFor,
    budget: MemoryBudget,
    selected: Option<R>,
    candidates: [Candidate<R>; N],
}

impl<B, R, const N: usize> SelectionReceipt<B, R, N> {
    /// Construct a planning receipt from its versioned cost model, policy inputs,
    /// selected winner (if feasible), and fixed candidate ledger.
    #[inline]
    pub const fn new(
        model: u16,
        requested: B,
        objective: OptimizeFor,
        budget: MemoryBudget,
        selected: Option<R>,
        candidates: [Candidate<R>; N],
    ) -> Self {
        Self {
            model,
            requested,
            objective,
            budget,
            selected,
            candidates,
        }
    }

    /// Return the cost-model version that produced this receipt.
    #[inline]
    pub const fn model(&self) -> u16 {
        self.model
    }

    /// Return the requested backend or policy mode.
    #[inline]
    pub const fn requested(&self) -> &B {
        &self.requested
    }

    /// Return the configured optimization objective.
    #[inline]
    pub const fn objective(&self) -> OptimizeFor {
        self.objective
    }

    /// Return the configured retained-byte budget.
    #[inline]
    pub const fn budget(&self) -> MemoryBudget {
        self.budget
    }

    /// Return the selected representation by value, or `None` if infeasible.
    #[inline]
    pub const fn selected(&self) -> Option<R>
    where
        R: Copy,
    {
        self.selected
    }

    /// Borrow the selected representation, or `None` if infeasible.
    #[inline]
    pub const fn selected_ref(&self) -> Option<&R> {
        self.selected.as_ref()
    }

    /// Return whether a feasible native candidate was selected.
    #[inline]
    pub const fn is_feasible(&self) -> bool {
        self.selected.is_some()
    }

    /// Return the evaluated closed native candidate table.
    #[inline]
    pub const fn candidates(&self) -> &[Candidate<R>; N] {
        &self.candidates
    }

    /// Return a zero-allocation `Display` formatter explaining this selection.
    #[inline]
    pub const fn explain(&self) -> SelectionExplain<'_, B, R, N> {
        SelectionExplain { receipt: self }
    }
}

/// Zero-allocation human-readable explanation view returned by
/// [`SelectionReceipt::explain`].
#[derive(Debug)]
pub struct SelectionExplain<'a, B, R, const N: usize> {
    receipt: &'a SelectionReceipt<B, R, N>,
}

impl<B, R, const N: usize> Clone for SelectionExplain<'_, B, R, N> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<B, R, const N: usize> Copy for SelectionExplain<'_, B, R, N> {}

impl<B: fmt::Display, R: fmt::Display, const N: usize> fmt::Display
    for SelectionExplain<'_, B, R, N>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "model=v{} requested={} objective={} budget={} selected=",
            self.receipt.model, self.receipt.requested, self.receipt.objective, self.receipt.budget,
        )?;
        match &self.receipt.selected {
            Some(repr) => write!(f, "{repr}")?,
            None => f.write_str("none")?,
        }
        for candidate in &self.receipt.candidates {
            write!(f, "\n  - {candidate}")?;
        }
        Ok(())
    }
}
