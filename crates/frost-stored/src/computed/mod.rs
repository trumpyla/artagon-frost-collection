//! Computed-set execution substrate: three-valued membership ([`Knowledge`]),
//! proven structural facts ([`SetFacts`], [`PairRelation`]), knowledge-bearing
//! borrowed views ([`KnownSetView`]), context-bound results ([`ContextBound`],
//! [`Completeness`]), ordered base-plus-delta overlays ([`DeltaOverlay`]), and
//! audited `REWRITE-*` set-expression simplification ([`ComputedPlanBuilder`],
//! [`ComputedSetPlan`], [`RewriteRule`]).
//!
//! # Architectural boundary (`ADR-0014` and `ADR-0026`)
//! Frost is a reusable collection and algebra library. This module provides
//! pure, domain-neutral mathematical primitives:
//! - Three-valued membership (`[KNOW-BOUNDS]`, strong Kleene connectives) and
//!   sound structural/relational facts (`SetFacts`, `PairRelation`) propagated
//!   across set operations.
//! - Context-keyed prepared values (`[CTX-KEY]`) that answer only for equal
//!   contexts and never upgrade completeness.
//! - Strictly ordered base-plus-delta replay (`[DELTA-REPLAY]`) with contiguous
//!   watermark verification, zero-copy overlay stacking, and ordered
//!   compaction.
//! - A closed, static list of audited algebraic rewrites (`REWRITE-*`)
//!   respecting [`ObservationProfile`] (`[SET-REP]` representative retention by
//!   default).
//!
//! Authorization policy evaluation, caveat engines, continuation token signing
//! or expiry, async streams, network or storage I/O, and external caching layers
//! are intentionally excluded and belong in external application repositories.
//!
//! # Snapshot boundary
//! Borrowed computed views ([`KnownSetView`], [`DeltaOverlay`],
//! [`SimplifiedView`], [`ComputedSetPlan`]) never implement
//! [`SnapshotValue`](crate::SnapshotValue).

pub mod knowledge;
pub mod overlay;
pub mod rewrite;

pub use knowledge::{
    BoundedSymmetricDifference, BoundedUnboundedDifference, Completeness, ContextBound,
    ContextMismatch, EmptySet, ExactUpper, InvalidKnowledgeBounds, Knowledge, KnownExactIter,
    KnownSetView, PairRelation, SetFacts, Unbounded, empty_known_view, empty_view,
};
pub use overlay::{
    DeltaError, DeltaOverlay, DeltaOverlayIter, DeltaOverlayUnorderedIter, SetEvent,
};
pub use rewrite::{
    ComputedPlanBuilder, ComputedSetPlan, ComputedSetPlanIter, ObservationProfile, PlanNodeId,
    REWRITE_CONTRACTS, RewriteContract, RewriteReceipt, RewriteRule, SimplifiedView,
    SimplifiedViewIter, simplify_difference, simplify_intersection, simplify_symmetric_difference,
    simplify_union,
};
