//! Audited `REWRITE-*` algebraic simplification contracts for borrowed set
//! views and expression plans.
//!
//! # Admission model (`docs/design/algebra/rewrite-contracts.md` and `ADR-0026`)
//! Rewrite admission is a closed, static audited list ([`REWRITE_CONTRACTS`]),
//! never a dynamic user-extensible runtime rewrite registry. Every admitted
//! rule specifies:
//! - its stable `REWRITE-*` identifier and equation,
//! - the [`ObservationProfile`] under which it is sound
//!   ([`ObservationProfile::RepresentativePreserving`] by default, preserving
//!   `[SET-REP]` left-biased representatives, versus
//!   [`ObservationProfile::MembershipOnly`] for membership/cardinality-only
//!   terminals),
//! - its preconditions, proof summary, known counterexample, and fallback.
//!
//! No rule commutes non-disjoint union/intersection, reassociates symmetric
//! difference (`(A △ B) △ C`), or applies right-biased absorption
//! (`(B ∩ A) ∪ A → A`) under [`ObservationProfile::RepresentativePreserving`].

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::iter::FusedIterator;
use core::mem::size_of;

use crate::computed::{ExactUpper, KnownSetView, PairRelation, SetFacts};
use crate::family::FrozenOrderedSet;
use crate::read::{BatchContains, ElementType, Elements, Len, SetContains};
use crate::set_view::{
    CountBounds, CountOverflow, Difference, Intersection, NodeContains, PreparedExprError,
    PreparedExprLimits, SetNode, SetSource, SetView, SetViewIter, SortedSetSource,
    SymmetricDifference, Union,
};

// ---------------------------------------------------------------------------
// Observation profile & static audited `REWRITE-*` contract table
// ---------------------------------------------------------------------------

/// Observation contract governing which algebraic rewrites are admissible.
///
/// Mirrors `docs/design/algebra/rewrite-contracts.md`: a rewrite's proof unit
/// includes its observation profile, not merely logical set membership.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ObservationProfile {
    /// Preserves exact `[SET-REP]` stored representatives (left representative
    /// for union, intersection, and difference; sole surviving operand for
    /// symmetric difference). Traversal order remains unspecified.
    #[default]
    RepresentativePreserving,
    /// Observes key-only logical membership and cardinality; stored
    /// representatives on overlapping keys and traversal order may change.
    MembershipOnly,
}

impl fmt::Display for ObservationProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::RepresentativePreserving => f.write_str("RepresentativePreserving"),
            Self::MembershipOnly => f.write_str("MembershipOnly"),
        }
    }
}

/// Closed enumeration of every audited `REWRITE-*` rule admitted by Frost's
/// computed-set simplifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RewriteRule {
    /// `REWRITE-SET-EMPTY-UNION-L`: `∅ ∪ R → R`.
    EmptyUnionLeft,
    /// `REWRITE-SET-EMPTY-UNION-R`: `L ∪ ∅ → L`.
    EmptyUnionRight,
    /// `REWRITE-SET-EMPTY-INTER`: `∅ ∩ R → ∅` and `L ∩ ∅ → ∅`.
    EmptyIntersection,
    /// `REWRITE-SET-EMPTY-DIFF-L`: `∅ \ R → ∅`.
    EmptyDifferenceLeft,
    /// `REWRITE-SET-EMPTY-DIFF-R`: `L \ ∅ → L`.
    EmptyDifferenceRight,
    /// `REWRITE-SET-EMPTY-XOR`: `∅ △ R → R` and `L △ ∅ → L`.
    EmptySymmetricDifference,
    /// `REWRITE-SET-IDEM-UNION`: `A ∪ A → A` (same pinned node).
    IdempotentUnion,
    /// `REWRITE-SET-IDEM-INTER`: `A ∩ A → A` (same pinned node).
    IdempotentIntersection,
    /// `REWRITE-SET-SELF-DIFF`: `A \ A → ∅` (same pinned node).
    SelfDifference,
    /// `REWRITE-SET-SELF-XOR`: `A △ A → ∅` (same pinned node).
    SelfSymmetricDifference,
    /// `REWRITE-SET-DISJOINT-INTER`: `A ∩ B → ∅` when `A ∩ B = ∅` is proven.
    DisjointIntersection,
    /// `REWRITE-SET-DISJOINT-DIFF`: `A \ B → A` when `A ∩ B = ∅` is proven.
    DisjointDifference,
    /// `REWRITE-SET-SUBSET-INTER`: `A ∩ B → A` when `A ⊆ B` is proven.
    SubsetIntersection,
    /// `REWRITE-SET-SUBSET-DIFF`: `A \ B → ∅` when `A ⊆ B` is proven.
    SubsetDifference,
    /// `REWRITE-SET-SUPERSET-UNION`: `A ∪ B → A` when `B ⊆ A` is proven.
    SupersetUnion,
    /// `REWRITE-SET-ABSORB-UNION`: `A ∪ (A ∩ B) → A` (left-first absorption).
    LeftAbsorbUnion,
    /// `REWRITE-SET-ABSORB-INTER`: `A ∩ (A ∪ B) → A` (left-first absorption).
    LeftAbsorbIntersection,
    /// `REWRITE-SET-DIFF-FUSION`: `(A \ B) \ C → A \ (B ∪ C)`.
    DifferenceFusion,
    /// `REWRITE-SET-SUBSET-UNION-MEM`: `A ∪ B → B` when `A ⊆ B` (`MembershipOnly`).
    SubsetUnionMembership,
    /// `REWRITE-SET-SUPERSET-INTER-MEM`: `A ∩ B → B` when `B ⊆ A` (`MembershipOnly`).
    SupersetIntersectionMembership,
}

/// Static audited contract record for one admitted `REWRITE-*` rule
/// (`docs/design/algebra/rewrite-contracts.md` evidence record schema).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RewriteContract {
    /// Stable catalog identifier (`REWRITE-SET-*`).
    pub id: &'static str,
    /// Matching [`RewriteRule`] variant.
    pub rule: RewriteRule,
    /// Algebraic rewrite equation.
    pub equation: &'static str,
    /// Minimum required observation profile.
    pub observation_profile: ObservationProfile,
    /// Required domain, context, and structural preconditions.
    pub preconditions: &'static str,
    /// Concise soundness and `[SET-REP]` proof argument.
    pub proof_summary: &'static str,
    /// Known invalid orientation or counterexample guarded against.
    pub counterexample: &'static str,
    /// Fallback when preconditions are not proven.
    pub fallback: &'static str,
}

/// Complete static audited list of admitted `REWRITE-*` rules.
pub const REWRITE_CONTRACTS: &[RewriteContract] = &[
    RewriteContract {
        id: "REWRITE-SET-EMPTY-UNION-L",
        rule: RewriteRule::EmptyUnionLeft,
        equation: "∅ ∪ R -> R",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Left operand proven empty in compatible context",
        proof_summary: "Left emits no elements; right representatives survive unchanged",
        counterexample: "Skipping context checks on an empty operand masks incompatible contexts",
        fallback: "Keep Union(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-EMPTY-UNION-R",
        rule: RewriteRule::EmptyUnionRight,
        equation: "L ∪ ∅ -> L",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Right operand proven empty in compatible context",
        proof_summary: "Right emits no elements; left representatives survive unchanged",
        counterexample: "Skipping context checks on an empty operand masks incompatible contexts",
        fallback: "Keep Union(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-EMPTY-INTER",
        rule: RewriteRule::EmptyIntersection,
        equation: "∅ ∩ R -> ∅ ; L ∩ ∅ -> ∅",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Either operand proven empty in compatible context",
        proof_summary: "No element belongs to both sides; empty result has no representatives",
        counterexample: "Skipping context checks on an empty operand masks incompatible contexts",
        fallback: "Keep Intersection(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-EMPTY-DIFF-L",
        rule: RewriteRule::EmptyDifferenceLeft,
        equation: "∅ \\ R -> ∅",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Left operand proven empty in compatible context",
        proof_summary: "Empty minuend leaves no surviving members",
        counterexample: "None on pure finite sets in compatible context",
        fallback: "Keep Difference(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-EMPTY-DIFF-R",
        rule: RewriteRule::EmptyDifferenceRight,
        equation: "L \\ ∅ -> L",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Right operand proven empty in compatible context",
        proof_summary: "No element is excluded; all left representatives survive unchanged",
        counterexample: "Incomplete negative source with empty lower bound is not proven empty",
        fallback: "Keep Difference(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-EMPTY-XOR",
        rule: RewriteRule::EmptySymmetricDifference,
        equation: "∅ △ R -> R ; L △ ∅ -> L",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Either operand proven empty in compatible context",
        proof_summary: "Sole surviving operand supplies all members and representatives",
        counterexample: "Reassociating three-way XOR fails [SET-REP] on equal differently tagged keys",
        fallback: "Keep SymmetricDifference(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-IDEM-UNION",
        rule: RewriteRule::IdempotentUnion,
        equation: "A ∪ A -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A",
        proof_summary: "Left operand is A and every right element is already in A with identical representative",
        counterexample: "Two logically equal sets with distinct metadata tags are not identical pinned sources",
        fallback: "Keep Union(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-IDEM-INTER",
        rule: RewriteRule::IdempotentIntersection,
        equation: "A ∩ A -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A",
        proof_summary: "Every element of A matches A and keeps A's representative",
        counterexample: "Two logically equal sets with distinct metadata tags must keep the left node",
        fallback: "Keep Intersection(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-SELF-DIFF",
        rule: RewriteRule::SelfDifference,
        equation: "A \\ A -> ∅",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A in the same snapshot",
        proof_summary: "Every member of A is excluded by A, leaving the empty set",
        counterexample: "Unpinned or differently versioned reads of A need not cancel",
        fallback: "Keep Difference(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-SELF-XOR",
        rule: RewriteRule::SelfSymmetricDifference,
        equation: "A △ A -> ∅",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A or distinct nodes proven PairRelation::Equal in the same snapshot",
        proof_summary: "Even parity cancels every element of equal logical sets",
        counterexample: "Unpinned or differently versioned reads of A need not cancel",
        fallback: "Keep SymmetricDifference(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-DISJOINT-INTER",
        rule: RewriteRule::DisjointIntersection,
        equation: "A ∩ B -> ∅ (Disjoint(A, B))",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Proven PairRelation::Disjoint(A, B) (e.g., non-overlapping ordered endpoints)",
        proof_summary: "Disjoint operands share no members; result is empty",
        counterexample: "Unverified disjointness claim loses shared members",
        fallback: "Keep Intersection(A, B)",
    },
    RewriteContract {
        id: "REWRITE-SET-DISJOINT-DIFF",
        rule: RewriteRule::DisjointDifference,
        equation: "A \\ B -> A (Disjoint(A, B))",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Proven PairRelation::Disjoint(A, B)",
        proof_summary: "No member of A lies in B, so every left member and representative survives",
        counterexample: "Unverified disjointness claim fails to exclude overlapping keys",
        fallback: "Keep Difference(A, B)",
    },
    RewriteContract {
        id: "REWRITE-SET-SUBSET-INTER",
        rule: RewriteRule::SubsetIntersection,
        equation: "A ∩ B -> A (A ⊆ B)",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Proven A ⊆ B (Subset or Equal)",
        proof_summary: "Every member of A lies in B and left representative is A",
        counterexample: "A ∩ B -> B when B ⊆ A violates [SET-REP] by replacing A's representatives with B's",
        fallback: "Keep Intersection(A, B)",
    },
    RewriteContract {
        id: "REWRITE-SET-SUBSET-DIFF",
        rule: RewriteRule::SubsetDifference,
        equation: "A \\ B -> ∅ (A ⊆ B)",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Proven A ⊆ B (Subset or Equal)",
        proof_summary: "Every member of A is excluded by B; result is empty",
        counterexample: "B ⊆ A does not empty A \\ B",
        fallback: "Keep Difference(A, B)",
    },
    RewriteContract {
        id: "REWRITE-SET-SUPERSET-UNION",
        rule: RewriteRule::SupersetUnion,
        equation: "A ∪ B -> A (B ⊆ A)",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Proven B ⊆ A (Superset or Equal)",
        proof_summary: "Every member of B is already present in A, and A holds left representatives",
        counterexample: "A ∪ B -> B when A ⊆ B violates [SET-REP] by dropping A's representatives",
        fallback: "Keep Union(A, B)",
    },
    RewriteContract {
        id: "REWRITE-SET-ABSORB-UNION",
        rule: RewriteRule::LeftAbsorbUnion,
        equation: "A ∪ (A ∩ B) -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Identical pinned node A appears on the left of both Union and nested Intersection",
        proof_summary: "A ∩ B ⊆ A and A is leftmost, so A's representatives win on every member",
        counterexample: "(B ∩ A) ∪ A -> A violates [SET-REP] because B ∩ A carries B's representatives",
        fallback: "Keep Union(A, Intersection(A, B))",
    },
    RewriteContract {
        id: "REWRITE-SET-ABSORB-INTER",
        rule: RewriteRule::LeftAbsorbIntersection,
        equation: "A ∩ (A ∪ B) -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Identical pinned node A appears on the left of both Intersection and nested Union",
        proof_summary: "A ⊆ A ∪ B and A is leftmost, so A's representatives survive unchanged",
        counterexample: "(B ∪ A) ∩ A -> A violates [SET-REP] because B ∪ A carries B's representatives on A ∩ B",
        fallback: "Keep Intersection(A, Union(A, B))",
    },
    RewriteContract {
        id: "REWRITE-SET-DIFF-FUSION",
        rule: RewriteRule::DifferenceFusion,
        equation: "(A \\ B) \\ C -> A \\ (B ∪ C)",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Pure finite set difference nodes",
        proof_summary: "x ∈ (A \\ B) \\ C iff x ∈ A ∧ x ∉ B ∧ x ∉ C iff x ∈ A \\ (B ∪ C); representatives come solely from A",
        counterexample: "(A \\ B) \\ C -> A \\ (B \\ C) is unsound whenever A ∩ B ∩ C ≠ ∅",
        fallback: "Keep Difference(Difference(A, B), C)",
    },
    RewriteContract {
        id: "REWRITE-SET-SUBSET-UNION-MEM",
        rule: RewriteRule::SubsetUnionMembership,
        equation: "A ∪ B -> B (A ⊆ B, MembershipOnly)",
        observation_profile: ObservationProfile::MembershipOnly,
        preconditions: "Proven A ⊆ B and ObservationProfile::MembershipOnly",
        proof_summary: "Membership of A ∪ B equals membership of B when A ⊆ B",
        counterexample: "Fails [SET-REP] when A and B carry distinct metadata on overlapping keys",
        fallback: "Keep Union(A, B) under RepresentativePreserving",
    },
    RewriteContract {
        id: "REWRITE-SET-SUPERSET-INTER-MEM",
        rule: RewriteRule::SupersetIntersectionMembership,
        equation: "A ∩ B -> B (B ⊆ A, MembershipOnly)",
        observation_profile: ObservationProfile::MembershipOnly,
        preconditions: "Proven B ⊆ A and ObservationProfile::MembershipOnly",
        proof_summary: "Membership of A ∩ B equals membership of B when B ⊆ A",
        counterexample: "Fails [SET-REP] when A and B carry distinct metadata on overlapping keys",
        fallback: "Keep Intersection(A, B) under RepresentativePreserving",
    },
];

impl RewriteRule {
    /// Look up the static audited [`RewriteContract`] for this rule.
    #[inline]
    pub const fn contract(self) -> &'static RewriteContract {
        let idx = match self {
            Self::EmptyUnionLeft => 0,
            Self::EmptyUnionRight => 1,
            Self::EmptyIntersection => 2,
            Self::EmptyDifferenceLeft => 3,
            Self::EmptyDifferenceRight => 4,
            Self::EmptySymmetricDifference => 5,
            Self::IdempotentUnion => 6,
            Self::IdempotentIntersection => 7,
            Self::SelfDifference => 8,
            Self::SelfSymmetricDifference => 9,
            Self::DisjointIntersection => 10,
            Self::DisjointDifference => 11,
            Self::SubsetIntersection => 12,
            Self::SubsetDifference => 13,
            Self::SupersetUnion => 14,
            Self::LeftAbsorbUnion => 15,
            Self::LeftAbsorbIntersection => 16,
            Self::DifferenceFusion => 17,
            Self::SubsetUnionMembership => 18,
            Self::SupersetIntersectionMembership => 19,
        };
        &REWRITE_CONTRACTS[idx]
    }

    /// Stable `REWRITE-SET-*` catalog identifier.
    #[inline]
    pub const fn id(self) -> &'static str {
        self.contract().id
    }

    /// Algebraic rewrite equation.
    #[inline]
    pub const fn equation(self) -> &'static str {
        self.contract().equation
    }

    /// Required [`ObservationProfile`] for soundness.
    #[inline]
    pub const fn observation_profile(self) -> ObservationProfile {
        self.contract().observation_profile
    }

    /// Returns `true` when the rule preserves `[SET-REP]` stored
    /// representatives.
    #[inline]
    pub const fn preserves_representatives(self) -> bool {
        matches!(
            self.observation_profile(),
            ObservationProfile::RepresentativePreserving
        )
    }

    /// Returns `true` if this rule is admissible under `profile`.
    #[inline]
    pub const fn is_admitted_under(self, profile: ObservationProfile) -> bool {
        match profile {
            ObservationProfile::RepresentativePreserving => self.preserves_representatives(),
            ObservationProfile::MembershipOnly => true,
        }
    }
}

impl fmt::Display for RewriteRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.id(), self.equation())
    }
}

// ---------------------------------------------------------------------------
// Zero-allocation typed `SetView` rewrite helpers (`SimplifiedView`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum SimplifiedKind<L, R, C> {
    Empty,
    Left(SetView<L>),
    Right(SetView<R>),
    Combined(SetView<C>),
}

/// Zero-allocation result of applying an audited `REWRITE-*` simplification to
/// two exact [`KnownSetView`] operands.
///
/// Short-circuits `contains`, `iter`, `is_empty`, and `try_count` directly to
/// the surviving simplified branch without heap allocation.
/// Never implements [`SnapshotValue`](crate::SnapshotValue).
#[derive(Clone, Copy, Debug)]
#[must_use = "simplified views are lazy and do nothing unless queried or iterated"]
pub struct SimplifiedView<L, R, C> {
    kind: SimplifiedKind<L, R, C>,
    facts: SetFacts,
    applied_rule: Option<RewriteRule>,
}

/// Fused iterator over a [`SimplifiedView`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct SimplifiedViewIter<'s, L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
    inner: SimplifiedIterInner<'s, L, R, C>,
}

enum SimplifiedIterInner<'s, L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
    Empty,
    Left(SetViewIter<'s, L>),
    Right(SetViewIter<'s, R>),
    Combined(SetViewIter<'s, C>),
}

impl<'s, L, R, C> fmt::Debug for SimplifiedViewIter<'s, L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let branch = match &self.inner {
            SimplifiedIterInner::Empty => "Empty",
            SimplifiedIterInner::Left(_) => "Left",
            SimplifiedIterInner::Right(_) => "Right",
            SimplifiedIterInner::Combined(_) => "Combined",
        };
        f.debug_struct("SimplifiedViewIter")
            .field("branch", &branch)
            .finish()
    }
}

impl<'s, L, R, C> Iterator for SimplifiedViewIter<'s, L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
    type Item = &'s L::Item;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            SimplifiedIterInner::Empty => None,
            SimplifiedIterInner::Left(it) => it.next(),
            SimplifiedIterInner::Right(it) => it.next(),
            SimplifiedIterInner::Combined(it) => it.next(),
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.inner {
            SimplifiedIterInner::Empty => (0, Some(0)),
            SimplifiedIterInner::Left(it) => it.size_hint(),
            SimplifiedIterInner::Right(it) => it.size_hint(),
            SimplifiedIterInner::Combined(it) => it.size_hint(),
        }
    }
}

impl<'s, L, R, C> FusedIterator for SimplifiedViewIter<'s, L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
}

impl<L, R, C> SimplifiedView<L, R, C> {
    /// Sound propagated [`SetFacts`] for this simplified view.
    #[inline]
    pub const fn facts(&self) -> SetFacts {
        self.facts
    }

    /// Sound cardinality bounds for this simplified view.
    #[inline]
    pub const fn bounds(&self) -> CountBounds {
        self.facts.bounds()
    }

    /// Audited [`RewriteRule`] applied to simplify this operation, if any.
    #[inline]
    pub const fn applied_rule(&self) -> Option<RewriteRule> {
        self.applied_rule
    }

    /// Returns `true` when an audited rewrite fired.
    #[inline]
    pub const fn was_simplified(&self) -> bool {
        self.applied_rule.is_some()
    }

    /// Test membership against the simplified branch without allocation.
    #[inline]
    pub fn contains<Q: ?Sized>(&self, query: &Q) -> bool
    where
        L: NodeContains<Q>,
        R: NodeContains<Q, Item = L::Item>,
        C: NodeContains<Q, Item = L::Item>,
    {
        match &self.kind {
            SimplifiedKind::Empty => false,
            SimplifiedKind::Left(v) => v.contains(query),
            SimplifiedKind::Right(v) => v.contains(query),
            SimplifiedKind::Combined(v) => v.contains(query),
        }
    }

    /// Iterate surviving members of the simplified branch without allocation.
    #[inline]
    pub fn iter<'s>(&'s self) -> SimplifiedViewIter<'s, L, R, C>
    where
        L: SetNode<'s>,
        L::Item: 's,
        R: SetNode<'s, Item = L::Item>,
        C: SetNode<'s, Item = L::Item>,
    {
        let inner = match &self.kind {
            SimplifiedKind::Empty => SimplifiedIterInner::Empty,
            SimplifiedKind::Left(v) => SimplifiedIterInner::Left(v.iter()),
            SimplifiedKind::Right(v) => SimplifiedIterInner::Right(v.iter()),
            SimplifiedKind::Combined(v) => SimplifiedIterInner::Combined(v.iter()),
        };
        SimplifiedViewIter { inner }
    }

    /// Return `true` if empty, using O(1) [`SetFacts`] shortcuts first.
    #[inline]
    pub fn is_empty<'s>(&'s self) -> bool
    where
        L: SetNode<'s>,
        L::Item: 's,
        R: SetNode<'s, Item = L::Item>,
        C: SetNode<'s, Item = L::Item>,
    {
        if self.facts.is_known_empty() {
            return true;
        }
        if self.facts.is_known_non_empty() {
            return false;
        }
        self.iter().next().is_none()
    }

    /// Count surviving members, short-circuiting in O(1) when exact cardinality
    /// is proven.
    ///
    /// # Errors
    /// Returns [`CountOverflow::ExceedsU128`] if enumeration overflows `u128`.
    pub fn try_count<'s>(&'s self) -> Result<u128, CountOverflow>
    where
        L: SetNode<'s>,
        L::Item: 's,
        R: SetNode<'s, Item = L::Item>,
        C: SetNode<'s, Item = L::Item>,
    {
        if let Some(exact) = self.facts.exact_cardinality() {
            return Ok(exact);
        }
        let mut total: u128 = 0;
        for _ in self {
            total = total.checked_add(1).ok_or(CountOverflow::ExceedsU128)?;
        }
        Ok(total)
    }
}

impl<'s, L, R, C> IntoIterator for &'s SimplifiedView<L, R, C>
where
    L: SetNode<'s>,
    L::Item: 's,
    R: SetNode<'s, Item = L::Item>,
    C: SetNode<'s, Item = L::Item>,
{
    type Item = &'s L::Item;
    type IntoIter = SimplifiedViewIter<'s, L, R, C>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Apply audited union rewrite rules (`REWRITE-SET-EMPTY-UNION-*`,
/// `REWRITE-SET-SUPERSET-UNION`, and under `MembershipOnly`,
/// `REWRITE-SET-SUBSET-UNION-MEM`) to two exact [`KnownSetView`]s.
pub fn simplify_union<L, R>(
    left: KnownSetView<L, ExactUpper>,
    right: KnownSetView<R, ExactUpper>,
    relation: PairRelation,
    profile: ObservationProfile,
) -> SimplifiedView<L, R, Union<L, R>> {
    let lf = left.facts();
    let rf = right.facts();
    let facts = lf.union(rf, relation);
    if lf.is_known_empty() {
        // REWRITE-SET-EMPTY-UNION-L
        return SimplifiedView {
            kind: SimplifiedKind::Right(right.into_view()),
            facts,
            applied_rule: Some(RewriteRule::EmptyUnionLeft),
        };
    }
    if rf.is_known_empty() {
        // REWRITE-SET-EMPTY-UNION-R
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::EmptyUnionRight),
        };
    }
    if relation.implies_superset() {
        // REWRITE-SET-SUPERSET-UNION (preserves [SET-REP] left reps)
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::SupersetUnion),
        };
    }
    if relation.implies_subset() && RewriteRule::SubsetUnionMembership.is_admitted_under(profile) {
        // REWRITE-SET-SUBSET-UNION-MEM (MembershipOnly)
        return SimplifiedView {
            kind: SimplifiedKind::Right(right.into_view()),
            facts,
            applied_rule: Some(RewriteRule::SubsetUnionMembership),
        };
    }
    SimplifiedView {
        kind: SimplifiedKind::Combined(left.into_view().union(right.into_view())),
        facts,
        applied_rule: None,
    }
}

/// Apply audited intersection rewrite rules (`REWRITE-SET-EMPTY-INTER`,
/// `REWRITE-SET-DISJOINT-INTER`, `REWRITE-SET-SUBSET-INTER`, and under
/// `MembershipOnly`, `REWRITE-SET-SUPERSET-INTER-MEM`) to two exact
/// [`KnownSetView`]s.
pub fn simplify_intersection<L, R>(
    left: KnownSetView<L, ExactUpper>,
    right: KnownSetView<R, ExactUpper>,
    relation: PairRelation,
    profile: ObservationProfile,
) -> SimplifiedView<L, R, Intersection<L, R>> {
    let lf = left.facts();
    let rf = right.facts();
    let facts = lf.intersection(rf, relation);
    if lf.is_known_empty() || rf.is_known_empty() {
        // REWRITE-SET-EMPTY-INTER
        return SimplifiedView {
            kind: SimplifiedKind::Empty,
            facts: SetFacts::empty(),
            applied_rule: Some(RewriteRule::EmptyIntersection),
        };
    }
    if relation.implies_disjoint() {
        // REWRITE-SET-DISJOINT-INTER
        return SimplifiedView {
            kind: SimplifiedKind::Empty,
            facts: SetFacts::empty(),
            applied_rule: Some(RewriteRule::DisjointIntersection),
        };
    }
    if relation.implies_subset() {
        // REWRITE-SET-SUBSET-INTER (preserves [SET-REP] left reps)
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::SubsetIntersection),
        };
    }
    if relation.implies_superset()
        && RewriteRule::SupersetIntersectionMembership.is_admitted_under(profile)
    {
        // REWRITE-SET-SUPERSET-INTER-MEM (MembershipOnly): the returned
        // iterator traverses `right`, so sortedness must come from `right`.
        let right_facts = SetFacts::with_bounds(facts.bounds(), rf.is_sorted_ascending());
        return SimplifiedView {
            kind: SimplifiedKind::Right(right.into_view()),
            facts: right_facts,
            applied_rule: Some(RewriteRule::SupersetIntersectionMembership),
        };
    }
    SimplifiedView {
        kind: SimplifiedKind::Combined(left.into_view().intersection(right.into_view())),
        facts,
        applied_rule: None,
    }
}

/// Apply audited difference rewrite rules (`REWRITE-SET-EMPTY-DIFF-*`,
/// `REWRITE-SET-SUBSET-DIFF`, `REWRITE-SET-DISJOINT-DIFF`) to two exact
/// [`KnownSetView`]s.
pub fn simplify_difference<L, R>(
    left: KnownSetView<L, ExactUpper>,
    right: KnownSetView<R, ExactUpper>,
    relation: PairRelation,
) -> SimplifiedView<L, R, Difference<L, R>> {
    let lf = left.facts();
    let rf = right.facts();
    let facts = lf.difference(rf, relation);
    if lf.is_known_empty() {
        // REWRITE-SET-EMPTY-DIFF-L
        return SimplifiedView {
            kind: SimplifiedKind::Empty,
            facts: SetFacts::empty(),
            applied_rule: Some(RewriteRule::EmptyDifferenceLeft),
        };
    }
    if rf.is_known_empty() {
        // REWRITE-SET-EMPTY-DIFF-R
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::EmptyDifferenceRight),
        };
    }
    if relation.implies_subset() {
        // REWRITE-SET-SUBSET-DIFF
        return SimplifiedView {
            kind: SimplifiedKind::Empty,
            facts: SetFacts::empty(),
            applied_rule: Some(RewriteRule::SubsetDifference),
        };
    }
    if relation.implies_disjoint() {
        // REWRITE-SET-DISJOINT-DIFF
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::DisjointDifference),
        };
    }
    SimplifiedView {
        kind: SimplifiedKind::Combined(left.into_view().difference(right.into_view())),
        facts,
        applied_rule: None,
    }
}

/// Apply audited symmetric-difference rewrite rules (`REWRITE-SET-EMPTY-XOR`,
/// `REWRITE-SET-SELF-XOR`) to two exact [`KnownSetView`]s.
pub fn simplify_symmetric_difference<L, R>(
    left: KnownSetView<L, ExactUpper>,
    right: KnownSetView<R, ExactUpper>,
    relation: PairRelation,
) -> SimplifiedView<L, R, SymmetricDifference<L, R>> {
    let lf = left.facts();
    let rf = right.facts();
    let facts = lf.symmetric_difference(rf, relation);
    if relation.implies_equal() {
        // REWRITE-SET-SELF-XOR (equal logical sets cancel completely)
        return SimplifiedView {
            kind: SimplifiedKind::Empty,
            facts: SetFacts::empty(),
            applied_rule: Some(RewriteRule::SelfSymmetricDifference),
        };
    }
    if lf.is_known_empty() {
        // REWRITE-SET-EMPTY-XOR
        return SimplifiedView {
            kind: SimplifiedKind::Right(right.into_view()),
            facts,
            applied_rule: Some(RewriteRule::EmptySymmetricDifference),
        };
    }
    if rf.is_known_empty() {
        // REWRITE-SET-EMPTY-XOR
        return SimplifiedView {
            kind: SimplifiedKind::Left(left.into_view()),
            facts,
            applied_rule: Some(RewriteRule::EmptySymmetricDifference),
        };
    }
    SimplifiedView {
        kind: SimplifiedKind::Combined(left.into_view().symmetric_difference(right.into_view())),
        facts,
        applied_rule: None,
    }
}

// ---------------------------------------------------------------------------
// Arbitrary-tree audited set-expression optimizer (`ComputedPlanBuilder` / `ComputedSetPlan`)
// ---------------------------------------------------------------------------

#[cfg(target_has_atomic = "ptr")]
type PlanArenaToken = alloc::sync::Arc<u8>;
#[cfg(not(target_has_atomic = "ptr"))]
type PlanArenaToken = alloc::rc::Rc<u8>;

/// Opaque node handle bound to a specific [`ComputedPlanBuilder`].
///
/// Each handle retains a reference-counted arena identity token (`Arc<u8>` on
/// pointer-atomic targets, `Rc<u8>` on targets without pointer atomics),
/// keeping its originating arena's allocation live and address-distinct for as
/// long as the handle exists. Passing a handle from another builder —
/// including a stale handle retained after its originating builder was dropped
/// or finalized — always fails with [`PreparedExprError::InvalidNode`].
///
/// Because each handle owns a token clone, `PlanNodeId` implements `Clone` (not
/// `Copy`), and both `PlanNodeId` and [`ComputedPlanBuilder`] are `!Send` and
/// `!Sync` on targets without pointer atomics (`!cfg(target_has_atomic =
/// "ptr")`). Within a single builder `Ord` is deterministic by topological
/// index; relative `Ord` ordering between handles from distinct builders is
/// unspecified.
#[derive(Clone)]
pub struct PlanNodeId {
    index: usize,
    arena: PlanArenaToken,
}

impl PlanNodeId {
    /// Zero-based topological index of this node in its builder.
    #[inline]
    pub const fn index(&self) -> usize {
        self.index
    }

    #[inline]
    fn arena_addr(&self) -> usize {
        PlanArenaToken::as_ptr(&self.arena).addr()
    }
}

impl fmt::Debug for PlanNodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PlanNodeId").field(&self.index).finish()
    }
}

impl PartialEq for PlanNodeId {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && PlanArenaToken::ptr_eq(&self.arena, &other.arena)
    }
}

impl Eq for PlanNodeId {}

impl PartialOrd for PlanNodeId {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PlanNodeId {
    #[inline]
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        (self.index, self.arena_addr()).cmp(&(other.index, other.arena_addr()))
    }
}

impl core::hash::Hash for PlanNodeId {
    #[inline]
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.index.hash(state);
        self.arena_addr().hash(state);
    }
}

/// Verification receipt explaining the simplification applied when lowering a
/// [`ComputedPlanBuilder`] into a [`ComputedSetPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteReceipt {
    profile: ObservationProfile,
    original_nodes: usize,
    simplified_nodes: usize,
    applied_rules: Vec<RewriteRule>,
    root_facts: SetFacts,
}

impl RewriteReceipt {
    /// Observation profile under which the plan was simplified.
    #[inline]
    pub const fn profile(&self) -> ObservationProfile {
        self.profile
    }

    /// Number of nodes allocated in the input expression arena.
    #[inline]
    pub const fn original_nodes(&self) -> usize {
        self.original_nodes
    }

    /// Number of live nodes surviving in the simplified plan (`0` for an empty
    /// constant plan, `1` for a single leaf).
    #[inline]
    pub const fn simplified_nodes(&self) -> usize {
        self.simplified_nodes
    }

    /// Audited `REWRITE-*` rules fired in deterministic bottom-up order.
    #[inline]
    pub fn applied_rules(&self) -> &[RewriteRule] {
        &self.applied_rules
    }

    /// Propagated [`SetFacts`] at the plan root.
    #[inline]
    pub const fn root_facts(&self) -> SetFacts {
        self.root_facts
    }

    /// Returns `true` when at least one audited rewrite fired.
    #[inline]
    pub fn was_simplified(&self) -> bool {
        !self.applied_rules.is_empty()
    }

    /// Returns `true` if `rule` fired during optimization.
    #[inline]
    pub fn contains_rule(&self, rule: RewriteRule) -> bool {
        self.applied_rules.contains(&rule)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlanNode {
    Empty,
    Leaf(usize),
    Union(usize, usize),
    Intersection(usize, usize),
    Difference(usize, usize),
    SymmetricDifference(usize, usize),
}

trait ComputedLeaf<T, Q: ?Sized> {
    fn leaf_contains(&self, query: &Q) -> bool;
    fn leaf_iter<'s>(&'s self) -> Box<dyn Iterator<Item = &'s T> + 's>;
}

impl<S, T, Q> ComputedLeaf<T, Q> for S
where
    S: SetSource<Item = T> + Elements + SetContains<Q> + ?Sized,
    Q: ?Sized,
{
    fn leaf_contains(&self, query: &Q) -> bool {
        SetContains::contains(self, query)
    }

    fn leaf_iter<'s>(&'s self) -> Box<dyn Iterator<Item = &'s T> + 's> {
        Box::new(self.elements().fuse())
    }
}

/// Arena builder for arbitrary borrowed set-expression trees supporting
/// sound [`SetFacts`], automatic O(1) ordered-endpoint disjointness proofs,
/// checked relation proving, and audited bottom-up `REWRITE-*` simplification.
pub struct ComputedPlanBuilder<'a, T, Q: ?Sized = T> {
    nodes: Vec<PlanNode>,
    facts: Vec<SetFacts>,
    leaves: Vec<&'a dyn ComputedLeaf<T, Q>>,
    ordered_endpoints: Vec<(usize, Option<(&'a T, &'a T)>)>,
    relations: BTreeMap<(usize, usize), PairRelation>,
    limits: PreparedExprLimits,
    arena: PlanArenaToken,
}

impl<T, Q: ?Sized> fmt::Debug for ComputedPlanBuilder<'_, T, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComputedPlanBuilder")
            .field("node_count", &self.nodes.len())
            .field("leaf_count", &self.leaves.len())
            .field("relation_count", &self.relations.len())
            .field("limits", &self.limits)
            .finish()
    }
}

impl<T, Q: ?Sized> Default for ComputedPlanBuilder<'_, T, Q> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, T, Q: ?Sized> ComputedPlanBuilder<'a, T, Q> {
    /// Create an empty builder with [`PreparedExprLimits::default`].
    pub fn new() -> Self {
        Self::with_limits(PreparedExprLimits::default())
    }

    /// Create an empty builder enforcing explicit node and leaf limits.
    pub fn with_limits(limits: PreparedExprLimits) -> Self {
        Self {
            nodes: Vec::new(),
            facts: Vec::new(),
            leaves: Vec::new(),
            ordered_endpoints: Vec::new(),
            relations: BTreeMap::new(),
            limits,
            arena: PlanArenaToken::new(0),
        }
    }

    /// Configured structural resource limits.
    #[inline]
    pub const fn limits(&self) -> PreparedExprLimits {
        self.limits
    }

    /// Number of allocated expression nodes.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of registered leaf sources.
    #[inline]
    pub fn leaf_count(&self) -> usize {
        self.leaves.len()
    }

    fn check_node_capacity(&self, extra: usize) -> Result<(), PreparedExprError> {
        let required = self.nodes.len().saturating_add(extra);
        if required > self.limits.max_nodes() {
            return Err(PreparedExprError::NodeLimitExceeded {
                required,
                max_nodes: self.limits.max_nodes(),
            });
        }
        Ok(())
    }

    fn validate_node(&self, id: &PlanNodeId) -> Result<usize, PreparedExprError> {
        if !PlanArenaToken::ptr_eq(&id.arena, &self.arena) || id.index >= self.nodes.len() {
            return Err(PreparedExprError::InvalidNode {
                index: id.index,
                node_count: self.nodes.len(),
            });
        }
        Ok(id.index)
    }

    fn make_id(&self, index: usize) -> PlanNodeId {
        PlanNodeId {
            index,
            arena: PlanArenaToken::clone(&self.arena),
        }
    }

    fn push_node(
        &mut self,
        node: PlanNode,
        facts: SetFacts,
    ) -> Result<PlanNodeId, PreparedExprError> {
        self.check_node_capacity(1)?;
        let idx = self.nodes.len();
        self.nodes.push(node);
        self.facts.push(facts);
        Ok(self.make_id(idx))
    }

    fn record_relation(&mut self, a: usize, b: usize, rel: PairRelation) {
        if a == b || rel == PairRelation::Unknown {
            return;
        }
        let (lo, hi, oriented) = if a < b {
            (a, b, rel)
        } else {
            (b, a, rel.flip())
        };
        self.relations.insert((lo, hi), oriented);
    }

    /// Allocate a proven-empty set node (`∅`).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::NodeLimitExceeded`] if `max_nodes` would be
    /// exceeded.
    pub fn try_empty(&mut self) -> Result<PlanNodeId, PreparedExprError> {
        self.push_node(PlanNode::Empty, SetFacts::empty())
    }

    /// Register a borrowed [`SetSource`] leaf deriving initial [`SetFacts`]
    /// from its `elements().size_hint()`.
    ///
    /// # Errors
    /// Returns [`PreparedExprError::LeafLimitExceeded`] or
    /// [`PreparedExprError::NodeLimitExceeded`] if limits would be exceeded.
    pub fn try_leaf<S>(&mut self, source: &'a S) -> Result<PlanNodeId, PreparedExprError>
    where
        S: SetSource<Item = T> + Elements + SetContains<Q>,
    {
        let facts =
            SetFacts::from_bounds(CountBounds::from_size_hint(source.elements().size_hint()));
        self.try_leaf_with_facts(source, facts)
    }

    /// Register a borrowed [`SetSource`] leaf together with sound caller
    /// [`SetFacts`].
    ///
    /// # Errors
    /// Returns [`PreparedExprError::LeafLimitExceeded`] or
    /// [`PreparedExprError::NodeLimitExceeded`] if limits would be exceeded.
    pub fn try_leaf_with_facts<S>(
        &mut self,
        source: &'a S,
        facts: SetFacts,
    ) -> Result<PlanNodeId, PreparedExprError>
    where
        S: SetSource<Item = T> + Elements + SetContains<Q>,
    {
        let required_leaves = self.leaves.len().saturating_add(1);
        if required_leaves > self.limits.max_leaves() {
            return Err(PreparedExprError::LeafLimitExceeded {
                required: required_leaves,
                max_leaves: self.limits.max_leaves(),
            });
        }
        self.check_node_capacity(1)?;
        let leaf_idx = self.leaves.len();
        self.leaves.push(source);
        let node_idx = self.nodes.len();
        self.nodes.push(PlanNode::Leaf(leaf_idx));
        self.facts.push(facts);
        Ok(self.make_id(node_idx))
    }

    /// Register an ascending sorted leaf ([`SortedSetSource`], such as
    /// `FrozenOrderedSet`, `MutableOrderedSet`, `BTreeSet`, or an ascending
    /// `DeltaOverlay`), recording exact cardinality, ascending order, and O(1)
    /// endpoint-disjointness proofs against every previously registered sorted
    /// leaf.
    ///
    /// # Errors
    /// Returns [`PreparedExprError::LeafLimitExceeded`] or
    /// [`PreparedExprError::NodeLimitExceeded`] if limits would be exceeded.
    pub fn try_ordered_leaf<S>(&mut self, source: &'a S) -> Result<PlanNodeId, PreparedExprError>
    where
        S: SortedSetSource<Item = T> + Elements + Len + SetContains<Q>,
        T: Ord,
    {
        let facts = SetFacts::exact(source.len() as u128, true);
        let id = self.try_leaf_with_facts(source, facts)?;
        let endpoints = source.first_element().zip(source.last_element());
        let mut new_rels = Vec::new();
        for &(other_idx, other_endpoints) in &self.ordered_endpoints {
            let rel = PairRelation::from_ordered_endpoints(other_endpoints, endpoints);
            if rel != PairRelation::Unknown {
                new_rels.push((other_idx, id.index, rel));
            }
        }
        for (a, b, rel) in new_rels {
            self.record_relation(a, b, rel);
        }
        self.ordered_endpoints.push((id.index, endpoints));
        Ok(id)
    }

    /// Record a sound caller-proven [`PairRelation`] between `left` and
    /// `right`.
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] if either handle is out of
    /// range.
    pub fn try_assert_relation(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
        relation: PairRelation,
    ) -> Result<(), PreparedExprError> {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        self.record_relation(l, r, relation);
        Ok(())
    }

    /// Machine-verify the strongest exact [`PairRelation`] between two
    /// subexpressions in this builder and record it for optimization.
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] if either handle is out of
    /// range.
    pub fn try_prove_relation(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
    ) -> Result<PairRelation, PreparedExprError>
    where
        T: Borrow<Q>,
    {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        if l == r {
            return Ok(PairRelation::Equal);
        }
        let l_sub_r = eval_is_subset(&self.nodes, &self.leaves, l, r);
        let r_sub_l = eval_is_subset(&self.nodes, &self.leaves, r, l);
        let rel = match (l_sub_r, r_sub_l) {
            (true, true) => PairRelation::Equal,
            (true, false) => PairRelation::Subset,
            (false, true) => PairRelation::Superset,
            (false, false) => {
                if eval_is_disjoint(&self.nodes, &self.leaves, l, r) {
                    PairRelation::Disjoint
                } else {
                    PairRelation::Unknown
                }
            }
        };
        self.record_relation(l, r, rel);
        Ok(rel)
    }

    /// Allocate a union node (`left ∪ right`).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] or
    /// [`PreparedExprError::NodeLimitExceeded`].
    pub fn try_union(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
    ) -> Result<PlanNodeId, PreparedExprError> {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        let facts = self.facts[l].union(self.facts[r], PairRelation::Unknown);
        self.push_node(PlanNode::Union(l, r), facts)
    }

    /// Allocate an intersection node (`left ∩ right`).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] or
    /// [`PreparedExprError::NodeLimitExceeded`].
    pub fn try_intersection(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
    ) -> Result<PlanNodeId, PreparedExprError> {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        let facts = self.facts[l].intersection(self.facts[r], PairRelation::Unknown);
        self.push_node(PlanNode::Intersection(l, r), facts)
    }

    /// Allocate a difference node (`left \ right`).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] or
    /// [`PreparedExprError::NodeLimitExceeded`].
    pub fn try_difference(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
    ) -> Result<PlanNodeId, PreparedExprError> {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        let facts = self.facts[l].difference(self.facts[r], PairRelation::Unknown);
        self.push_node(PlanNode::Difference(l, r), facts)
    }

    /// Allocate a symmetric-difference node (`left △ right`).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] or
    /// [`PreparedExprError::NodeLimitExceeded`].
    pub fn try_symmetric_difference(
        &mut self,
        left: &PlanNodeId,
        right: &PlanNodeId,
    ) -> Result<PlanNodeId, PreparedExprError> {
        let l = self.validate_node(left)?;
        let r = self.validate_node(right)?;
        let facts = self.facts[l].symmetric_difference(self.facts[r], PairRelation::Unknown);
        self.push_node(PlanNode::SymmetricDifference(l, r), facts)
    }

    /// Finalize the plan rooted at `root` **without** applying any rewrites.
    ///
    /// Useful as an exact unoptimized baseline for differential testing
    /// against [`try_optimize`](Self::try_optimize).
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] if `root` is out of range.
    pub fn try_build_unoptimized(
        self,
        root: &PlanNodeId,
    ) -> Result<ComputedSetPlan<'a, T, Q>, PreparedExprError> {
        let root_idx = self.validate_node(root)?;
        let original_nodes = self.nodes.len();
        let root_facts = self.facts[root_idx];
        let (nodes, new_root) = compact_reachable(&self.nodes, root_idx);
        let simplified_nodes = live_node_count(&nodes, new_root);
        let receipt = RewriteReceipt {
            profile: ObservationProfile::RepresentativePreserving,
            original_nodes,
            simplified_nodes,
            applied_rules: Vec::new(),
            root_facts,
        };
        Ok(ComputedSetPlan {
            nodes: nodes.into_boxed_slice(),
            leaves: self.leaves.into_boxed_slice(),
            root: new_root,
            facts: root_facts,
            receipt,
        })
    }

    /// Simplify the expression rooted at `root` bottom-up using only audited
    /// `REWRITE-*` rules admitted under `profile`, returning the executable
    /// [`ComputedSetPlan`] and its [`RewriteReceipt`].
    ///
    /// # Errors
    /// Returns [`PreparedExprError::InvalidNode`] if `root` is out of range.
    pub fn try_optimize(
        self,
        root: &PlanNodeId,
        profile: ObservationProfile,
    ) -> Result<ComputedSetPlan<'a, T, Q>, PreparedExprError> {
        let root_idx = self.validate_node(root)?;
        let original_nodes = self.nodes.len();

        let mut opt = OptimizerState::new(profile, &self.relations);
        for (orig_idx, &node) in self.nodes.iter().enumerate() {
            let orig_fact = self.facts[orig_idx];
            let sim_idx = match node {
                PlanNode::Empty => opt.empty_node(),
                PlanNode::Leaf(li) => {
                    if orig_fact.is_known_empty() {
                        opt.empty_node()
                    } else {
                        opt.push_node(PlanNode::Leaf(li), orig_fact)
                    }
                }
                PlanNode::Union(l, r) => {
                    let sl = opt.orig_to_sim[l];
                    let sr = opt.orig_to_sim[r];
                    opt.simplify_union(sl, sr)
                }
                PlanNode::Intersection(l, r) => {
                    let sl = opt.orig_to_sim[l];
                    let sr = opt.orig_to_sim[r];
                    opt.simplify_intersection(sl, sr)
                }
                PlanNode::Difference(l, r) => {
                    let sl = opt.orig_to_sim[l];
                    let sr = opt.orig_to_sim[r];
                    opt.simplify_difference(sl, sr)
                }
                PlanNode::SymmetricDifference(l, r) => {
                    let sl = opt.orig_to_sim[l];
                    let sr = opt.orig_to_sim[r];
                    opt.simplify_sym_diff(sl, sr)
                }
            };
            opt.bind_original(orig_idx, sim_idx);
        }

        let sim_root = opt.orig_to_sim[root_idx];
        let root_facts = opt.facts[sim_root];
        let (nodes, new_root) = compact_reachable(&opt.nodes, sim_root);
        let simplified_nodes = live_node_count(&nodes, new_root);
        let receipt = RewriteReceipt {
            profile,
            original_nodes,
            simplified_nodes,
            applied_rules: opt.applied_rules,
            root_facts,
        };

        Ok(ComputedSetPlan {
            nodes: nodes.into_boxed_slice(),
            leaves: self.leaves.into_boxed_slice(),
            root: new_root,
            facts: root_facts,
            receipt,
        })
    }
}

struct OptimizerState<'r> {
    profile: ObservationProfile,
    orig_relations: &'r BTreeMap<(usize, usize), PairRelation>,
    orig_to_sim: Vec<usize>,
    nodes: Vec<PlanNode>,
    facts: Vec<SetFacts>,
    sim_relations: BTreeMap<(usize, usize), PairRelation>,
    applied_rules: Vec<RewriteRule>,
    empty_idx: Option<usize>,
}

impl<'r> OptimizerState<'r> {
    fn new(
        profile: ObservationProfile,
        orig_relations: &'r BTreeMap<(usize, usize), PairRelation>,
    ) -> Self {
        Self {
            profile,
            orig_relations,
            orig_to_sim: Vec::new(),
            nodes: Vec::new(),
            facts: Vec::new(),
            sim_relations: BTreeMap::new(),
            applied_rules: Vec::new(),
            empty_idx: None,
        }
    }

    fn empty_node(&mut self) -> usize {
        if let Some(idx) = self.empty_idx {
            idx
        } else {
            let idx = self.push_node(PlanNode::Empty, SetFacts::empty());
            self.empty_idx = Some(idx);
            idx
        }
    }

    fn push_node(&mut self, node: PlanNode, facts: SetFacts) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(node);
        self.facts.push(facts);
        idx
    }

    fn record_sim_relation(&mut self, a: usize, b: usize, rel: PairRelation) {
        if a == b || rel == PairRelation::Unknown {
            return;
        }
        let (lo, hi, oriented) = if a < b {
            (a, b, rel)
        } else {
            (b, a, rel.flip())
        };
        self.sim_relations.insert((lo, hi), oriented);
    }

    fn bind_original(&mut self, orig_idx: usize, sim_idx: usize) {
        self.orig_to_sim.push(sim_idx);
        // Transfer any original relations referencing `orig_idx` and an earlier node.
        let mut to_add = Vec::new();
        for (&(oa, ob), &rel) in self.orig_relations {
            if oa == orig_idx && ob < orig_idx {
                to_add.push((sim_idx, self.orig_to_sim[ob], rel));
            } else if ob == orig_idx && oa < orig_idx {
                to_add.push((self.orig_to_sim[oa], sim_idx, rel));
            }
        }
        for (sa, sb, rel) in to_add {
            self.record_sim_relation(sa, sb, rel);
        }
    }

    fn direct_relation(&self, a: usize, b: usize) -> PairRelation {
        if a == b {
            return PairRelation::Equal;
        }
        if a < b {
            self.sim_relations
                .get(&(a, b))
                .copied()
                .unwrap_or(PairRelation::Unknown)
        } else {
            self.sim_relations
                .get(&(b, a))
                .copied()
                .map_or(PairRelation::Unknown, PairRelation::flip)
        }
    }

    fn is_direct_disjoint(&self, a: usize, b: usize) -> bool {
        self.facts[a].is_known_empty()
            || self.facts[b].is_known_empty()
            || self.direct_relation(a, b).implies_disjoint()
    }

    /// Derive a sound [`PairRelation`] between simplified nodes `a` and `b`
    /// using stored relations plus bounded 1-step structural rules (no recursion).
    fn lookup_relation(&self, a: usize, b: usize) -> PairRelation {
        let direct = self.direct_relation(a, b);
        if direct != PairRelation::Unknown {
            return direct;
        }
        // Structural containment / disjointness from node constructors.
        match self.nodes[a] {
            PlanNode::Difference(x, y) => {
                if y == b || self.is_direct_disjoint(x, b) {
                    return PairRelation::Disjoint;
                }
                if x == b {
                    return PairRelation::Subset;
                }
            }
            PlanNode::Intersection(x, y) => {
                if self.is_direct_disjoint(x, b) || self.is_direct_disjoint(y, b) {
                    return PairRelation::Disjoint;
                }
                if x == b || y == b {
                    return PairRelation::Subset;
                }
            }
            PlanNode::Union(x, y) => {
                if self.is_direct_disjoint(x, b) && self.is_direct_disjoint(y, b) {
                    return PairRelation::Disjoint;
                }
                if x == b || y == b {
                    return PairRelation::Superset;
                }
            }
            PlanNode::Empty | PlanNode::Leaf(_) | PlanNode::SymmetricDifference(_, _) => {}
        }
        match self.nodes[b] {
            PlanNode::Difference(x, y) => {
                if y == a || self.is_direct_disjoint(x, a) {
                    return PairRelation::Disjoint;
                }
                if x == a {
                    return PairRelation::Superset;
                }
            }
            PlanNode::Intersection(x, y) => {
                if self.is_direct_disjoint(x, a) || self.is_direct_disjoint(y, a) {
                    return PairRelation::Disjoint;
                }
                if x == a || y == a {
                    return PairRelation::Superset;
                }
            }
            PlanNode::Union(x, y) => {
                if self.is_direct_disjoint(x, a) && self.is_direct_disjoint(y, a) {
                    return PairRelation::Disjoint;
                }
                if x == a || y == a {
                    return PairRelation::Subset;
                }
            }
            PlanNode::Empty | PlanNode::Leaf(_) | PlanNode::SymmetricDifference(_, _) => {}
        }
        PairRelation::Unknown
    }

    fn simplify_union(&mut self, l: usize, r: usize) -> usize {
        if self.facts[l].is_known_empty() {
            // REWRITE-SET-EMPTY-UNION-L
            self.applied_rules.push(RewriteRule::EmptyUnionLeft);
            return r;
        }
        if self.facts[r].is_known_empty() {
            // REWRITE-SET-EMPTY-UNION-R
            self.applied_rules.push(RewriteRule::EmptyUnionRight);
            return l;
        }
        if l == r {
            // REWRITE-SET-IDEM-UNION
            self.applied_rules.push(RewriteRule::IdempotentUnion);
            return l;
        }
        if matches!(self.nodes[r], PlanNode::Intersection(x, _) if x == l) {
            // REWRITE-SET-ABSORB-UNION: A ∪ (A ∩ B) -> A
            self.applied_rules.push(RewriteRule::LeftAbsorbUnion);
            return l;
        }
        let rel = self.lookup_relation(l, r);
        if rel.implies_superset() {
            // REWRITE-SET-SUPERSET-UNION: B ⊆ A => A ∪ B -> A
            self.applied_rules.push(RewriteRule::SupersetUnion);
            return l;
        }
        if rel.implies_subset()
            && RewriteRule::SubsetUnionMembership.is_admitted_under(self.profile)
        {
            // REWRITE-SET-SUBSET-UNION-MEM: A ⊆ B => A ∪ B -> B (MembershipOnly)
            self.applied_rules.push(RewriteRule::SubsetUnionMembership);
            return r;
        }
        let facts = self.facts[l].union(self.facts[r], rel);
        self.push_node(PlanNode::Union(l, r), facts)
    }

    fn simplify_intersection(&mut self, l: usize, r: usize) -> usize {
        if self.facts[l].is_known_empty() || self.facts[r].is_known_empty() {
            // REWRITE-SET-EMPTY-INTER
            self.applied_rules.push(RewriteRule::EmptyIntersection);
            return self.empty_node();
        }
        if l == r {
            // REWRITE-SET-IDEM-INTER
            self.applied_rules.push(RewriteRule::IdempotentIntersection);
            return l;
        }
        if matches!(self.nodes[r], PlanNode::Union(x, _) if x == l) {
            // REWRITE-SET-ABSORB-INTER: A ∩ (A ∪ B) -> A
            self.applied_rules.push(RewriteRule::LeftAbsorbIntersection);
            return l;
        }
        let rel = self.lookup_relation(l, r);
        if rel.implies_disjoint() {
            // REWRITE-SET-DISJOINT-INTER
            self.applied_rules.push(RewriteRule::DisjointIntersection);
            return self.empty_node();
        }
        if rel.implies_subset() {
            // REWRITE-SET-SUBSET-INTER: A ⊆ B => A ∩ B -> A
            self.applied_rules.push(RewriteRule::SubsetIntersection);
            return l;
        }
        if rel.implies_superset()
            && RewriteRule::SupersetIntersectionMembership.is_admitted_under(self.profile)
        {
            // REWRITE-SET-SUPERSET-INTER-MEM: B ⊆ A => A ∩ B -> B (MembershipOnly)
            self.applied_rules
                .push(RewriteRule::SupersetIntersectionMembership);
            return r;
        }
        let facts = self.facts[l].intersection(self.facts[r], rel);
        self.push_node(PlanNode::Intersection(l, r), facts)
    }

    fn simplify_difference(&mut self, l: usize, r: usize) -> usize {
        if self.facts[l].is_known_empty() {
            // REWRITE-SET-EMPTY-DIFF-L
            self.applied_rules.push(RewriteRule::EmptyDifferenceLeft);
            return self.empty_node();
        }
        if self.facts[r].is_known_empty() {
            // REWRITE-SET-EMPTY-DIFF-R
            self.applied_rules.push(RewriteRule::EmptyDifferenceRight);
            return l;
        }
        if l == r {
            // REWRITE-SET-SELF-DIFF
            self.applied_rules.push(RewriteRule::SelfDifference);
            return self.empty_node();
        }
        let rel = self.lookup_relation(l, r);
        if rel.implies_subset() {
            // REWRITE-SET-SUBSET-DIFF
            self.applied_rules.push(RewriteRule::SubsetDifference);
            return self.empty_node();
        }
        if rel.implies_disjoint() {
            // REWRITE-SET-DISJOINT-DIFF
            self.applied_rules.push(RewriteRule::DisjointDifference);
            return l;
        }
        if let PlanNode::Difference(a, b) = self.nodes[l] {
            // REWRITE-SET-DIFF-FUSION: (A \ B) \ C -> A \ (B ∪ C)
            self.applied_rules.push(RewriteRule::DifferenceFusion);
            let merged_sub = self.simplify_union(b, r);
            return self.simplify_difference(a, merged_sub);
        }
        let facts = self.facts[l].difference(self.facts[r], rel);
        self.push_node(PlanNode::Difference(l, r), facts)
    }

    fn simplify_sym_diff(&mut self, l: usize, r: usize) -> usize {
        if l == r {
            // REWRITE-SET-SELF-XOR
            self.applied_rules
                .push(RewriteRule::SelfSymmetricDifference);
            return self.empty_node();
        }
        if self.facts[l].is_known_empty() {
            // REWRITE-SET-EMPTY-XOR
            self.applied_rules
                .push(RewriteRule::EmptySymmetricDifference);
            return r;
        }
        if self.facts[r].is_known_empty() {
            // REWRITE-SET-EMPTY-XOR
            self.applied_rules
                .push(RewriteRule::EmptySymmetricDifference);
            return l;
        }
        let rel = self.lookup_relation(l, r);
        if rel.implies_equal() {
            // REWRITE-SET-SELF-XOR (equal logical sets cancel completely)
            self.applied_rules
                .push(RewriteRule::SelfSymmetricDifference);
            return self.empty_node();
        }
        let facts = self.facts[l].symmetric_difference(self.facts[r], rel);
        self.push_node(PlanNode::SymmetricDifference(l, r), facts)
    }
}

fn compact_reachable(nodes: &[PlanNode], root: usize) -> (Vec<PlanNode>, usize) {
    let mut visited = alloc::vec![false; nodes.len()];
    let mut stack = alloc::vec![root];
    while let Some(idx) = stack.pop() {
        if visited[idx] {
            continue;
        }
        visited[idx] = true;
        match nodes[idx] {
            PlanNode::Empty | PlanNode::Leaf(_) => {}
            PlanNode::Union(l, r)
            | PlanNode::Intersection(l, r)
            | PlanNode::Difference(l, r)
            | PlanNode::SymmetricDifference(l, r) => {
                stack.push(l);
                stack.push(r);
            }
        }
    }

    let mut remap = alloc::vec![0_usize; nodes.len()];
    let mut compacted = Vec::new();
    for (old_idx, &node) in nodes.iter().enumerate() {
        if !visited[old_idx] {
            continue;
        }
        let mapped = match node {
            PlanNode::Empty => PlanNode::Empty,
            PlanNode::Leaf(li) => PlanNode::Leaf(li),
            PlanNode::Union(l, r) => PlanNode::Union(remap[l], remap[r]),
            PlanNode::Intersection(l, r) => PlanNode::Intersection(remap[l], remap[r]),
            PlanNode::Difference(l, r) => PlanNode::Difference(remap[l], remap[r]),
            PlanNode::SymmetricDifference(l, r) => {
                PlanNode::SymmetricDifference(remap[l], remap[r])
            }
        };
        remap[old_idx] = compacted.len();
        compacted.push(mapped);
    }
    (compacted, remap[root])
}

fn live_node_count(nodes: &[PlanNode], root: usize) -> usize {
    match nodes[root] {
        PlanNode::Empty => 0,
        _ => nodes.len(),
    }
}

// ---------------------------------------------------------------------------
// Iterative stack-safe evaluator & `ComputedSetPlan<'a, T, Q>`
// ---------------------------------------------------------------------------

const INLINE_EVAL_DEPTH: usize = 32;

fn try_eval_inline<T, Q: ?Sized>(
    nodes: &[PlanNode],
    leaves: &[&dyn ComputedLeaf<T, Q>],
    start: usize,
    query: &Q,
) -> Option<bool> {
    let mut frames = [(0_usize, 0_u8); INLINE_EVAL_DEPTH];
    let mut values = [false; INLINE_EVAL_DEPTH];
    let mut f_len: usize = 1;
    let mut v_len: usize = 0;
    frames[0] = (start, 0);

    while f_len > 0 {
        f_len -= 1;
        let (idx, stage) = frames[f_len];
        match (stage, nodes[idx]) {
            (0, PlanNode::Empty) => {
                if v_len == INLINE_EVAL_DEPTH {
                    return None;
                }
                values[v_len] = false;
                v_len += 1;
            }
            (0, PlanNode::Leaf(li)) => {
                if v_len == INLINE_EVAL_DEPTH {
                    return None;
                }
                values[v_len] = leaves[li].leaf_contains(query);
                v_len += 1;
            }
            (
                0,
                PlanNode::Union(l, _)
                | PlanNode::Intersection(l, _)
                | PlanNode::Difference(l, _)
                | PlanNode::SymmetricDifference(l, _),
            ) => {
                if f_len + 2 > INLINE_EVAL_DEPTH {
                    return None;
                }
                frames[f_len] = (idx, 1);
                frames[f_len + 1] = (l, 0);
                f_len += 2;
            }
            (1, PlanNode::Union(_, r)) => {
                v_len -= 1;
                if values[v_len] {
                    values[v_len] = true;
                    v_len += 1;
                } else {
                    frames[f_len] = (r, 0);
                    f_len += 1;
                }
            }
            (1, PlanNode::Intersection(_, r)) => {
                v_len -= 1;
                if values[v_len] {
                    frames[f_len] = (r, 0);
                    f_len += 1;
                } else {
                    values[v_len] = false;
                    v_len += 1;
                }
            }
            (1, PlanNode::Difference(_, r)) => {
                v_len -= 1;
                if values[v_len] {
                    if f_len + 2 > INLINE_EVAL_DEPTH {
                        return None;
                    }
                    frames[f_len] = (idx, 2);
                    frames[f_len + 1] = (r, 0);
                    f_len += 2;
                } else {
                    values[v_len] = false;
                    v_len += 1;
                }
            }
            (1, PlanNode::SymmetricDifference(_, r)) => {
                if f_len + 2 > INLINE_EVAL_DEPTH {
                    return None;
                }
                frames[f_len] = (idx, 2);
                frames[f_len + 1] = (r, 0);
                f_len += 2;
            }
            (2, PlanNode::Difference(_, _)) => {
                let rv = values[v_len - 1];
                values[v_len - 1] = !rv;
            }
            (2, PlanNode::SymmetricDifference(_, _)) => {
                let rv = values[v_len - 1];
                let lv = values[v_len - 2];
                v_len -= 1;
                values[v_len - 1] = lv ^ rv;
            }
            _ => unreachable!("invalid evaluation stage for computed plan node"),
        }
    }
    Some(values[0])
}

fn eval_with_scratch<T, Q: ?Sized>(
    nodes: &[PlanNode],
    leaves: &[&dyn ComputedLeaf<T, Q>],
    start: usize,
    query: &Q,
    frames: &mut Vec<(usize, u8)>,
    values: &mut Vec<bool>,
) -> bool {
    frames.clear();
    values.clear();
    frames.push((start, 0));

    while let Some((idx, stage)) = frames.pop() {
        match (stage, nodes[idx]) {
            (0, PlanNode::Empty) => values.push(false),
            (0, PlanNode::Leaf(li)) => values.push(leaves[li].leaf_contains(query)),
            (
                0,
                PlanNode::Union(l, _)
                | PlanNode::Intersection(l, _)
                | PlanNode::Difference(l, _)
                | PlanNode::SymmetricDifference(l, _),
            ) => {
                frames.push((idx, 1));
                frames.push((l, 0));
            }
            (1, PlanNode::Union(_, r)) => {
                let lv = values.pop().unwrap_or(false);
                if lv {
                    values.push(true);
                } else {
                    frames.push((r, 0));
                }
            }
            (1, PlanNode::Intersection(_, r)) => {
                let lv = values.pop().unwrap_or(false);
                if lv {
                    frames.push((r, 0));
                } else {
                    values.push(false);
                }
            }
            (1, PlanNode::Difference(_, r)) => {
                let lv = values.pop().unwrap_or(false);
                if lv {
                    frames.push((idx, 2));
                    frames.push((r, 0));
                } else {
                    values.push(false);
                }
            }
            (1, PlanNode::SymmetricDifference(_, r)) => {
                frames.push((idx, 2));
                frames.push((r, 0));
            }
            (2, PlanNode::Difference(_, _)) => {
                let rv = values.pop().unwrap_or(false);
                values.push(!rv);
            }
            (2, PlanNode::SymmetricDifference(_, _)) => {
                let rv = values.pop().unwrap_or(false);
                let lv = values.pop().unwrap_or(false);
                values.push(lv ^ rv);
            }
            _ => unreachable!("invalid evaluation stage for computed plan node"),
        }
    }
    values.pop().unwrap_or(false)
}

fn eval_contains<T, Q: ?Sized>(
    nodes: &[PlanNode],
    leaves: &[&dyn ComputedLeaf<T, Q>],
    start: usize,
    query: &Q,
) -> bool {
    match nodes[start] {
        PlanNode::Empty => return false,
        PlanNode::Leaf(li) => return leaves[li].leaf_contains(query),
        _ => {}
    }
    if let Some(ans) = try_eval_inline(nodes, leaves, start, query) {
        return ans;
    }
    let mut frames = Vec::with_capacity(INLINE_EVAL_DEPTH * 2);
    let mut values = Vec::with_capacity(INLINE_EVAL_DEPTH);
    eval_with_scratch(nodes, leaves, start, query, &mut frames, &mut values)
}

#[derive(Clone, Copy, Debug)]
enum IterTask {
    Visit(usize),
    PushGuard(usize, bool),
    PopGuard,
}

fn eval_is_subset<T: Borrow<Q>, Q: ?Sized>(
    nodes: &[PlanNode],
    leaves: &[&dyn ComputedLeaf<T, Q>],
    left: usize,
    right: usize,
) -> bool {
    let mut iter = PlanIterCore::new(nodes, leaves, left, CountBounds::unbounded(), false);
    let mut frames = Vec::new();
    let mut values = Vec::new();
    for item in iter.by_ref() {
        if !eval_with_scratch(
            nodes,
            leaves,
            right,
            item.borrow(),
            &mut frames,
            &mut values,
        ) {
            return false;
        }
    }
    true
}

fn eval_is_disjoint<T: Borrow<Q>, Q: ?Sized>(
    nodes: &[PlanNode],
    leaves: &[&dyn ComputedLeaf<T, Q>],
    left: usize,
    right: usize,
) -> bool {
    let mut iter = PlanIterCore::new(nodes, leaves, left, CountBounds::unbounded(), false);
    let mut frames = Vec::new();
    let mut values = Vec::new();
    for item in iter.by_ref() {
        if eval_with_scratch(
            nodes,
            leaves,
            right,
            item.borrow(),
            &mut frames,
            &mut values,
        ) {
            return false;
        }
    }
    true
}

struct PlanIterCore<'e, 'a, T, Q: ?Sized> {
    nodes: &'e [PlanNode],
    leaves: &'e [&'a dyn ComputedLeaf<T, Q>],
    tasks: Vec<IterTask>,
    guards: Vec<(usize, bool)>,
    active_leaf: Option<Box<dyn Iterator<Item = &'e T> + 'e>>,
    eval_frames: Vec<(usize, u8)>,
    eval_values: Vec<bool>,
    remaining: CountBounds,
    done: bool,
}

impl<'e, 'a, T, Q: ?Sized> PlanIterCore<'e, 'a, T, Q> {
    fn new(
        nodes: &'e [PlanNode],
        leaves: &'e [&'a dyn ComputedLeaf<T, Q>],
        root: usize,
        remaining: CountBounds,
        known_empty: bool,
    ) -> Self {
        let mut tasks = Vec::new();
        let done = known_empty || matches!(nodes[root], PlanNode::Empty);
        if !done {
            tasks.push(IterTask::Visit(root));
        }
        Self {
            nodes,
            leaves,
            tasks,
            guards: Vec::new(),
            active_leaf: None,
            eval_frames: Vec::new(),
            eval_values: Vec::new(),
            remaining: if done {
                CountBounds::empty()
            } else {
                remaining
            },
            done,
        }
    }
}

impl<'e, T, Q> Iterator for PlanIterCore<'e, '_, T, Q>
where
    T: Borrow<Q>,
    Q: ?Sized,
{
    type Item = &'e T;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        loop {
            if let Some(leaf_iter) = self.active_leaf.as_mut() {
                for candidate in leaf_iter.by_ref() {
                    let q = candidate.borrow();
                    let mut passed = true;
                    for &(guard_node, want_present) in &self.guards {
                        let actual = eval_with_scratch(
                            self.nodes,
                            self.leaves,
                            guard_node,
                            q,
                            &mut self.eval_frames,
                            &mut self.eval_values,
                        );
                        if actual != want_present {
                            passed = false;
                            break;
                        }
                    }
                    if passed {
                        self.remaining = self.remaining.consume_one();
                        return Some(candidate);
                    }
                }
                self.active_leaf = None;
            }

            let Some(task) = self.tasks.pop() else {
                self.done = true;
                self.remaining = CountBounds::empty();
                return None;
            };
            match task {
                IterTask::PopGuard => {
                    let _ = self.guards.pop();
                }
                IterTask::PushGuard(node, want) => {
                    self.guards.push((node, want));
                }
                IterTask::Visit(node_idx) => match self.nodes[node_idx] {
                    PlanNode::Empty => {}
                    PlanNode::Leaf(leaf_idx) => {
                        let leaf: &'e dyn ComputedLeaf<T, Q> = self.leaves[leaf_idx];
                        self.active_leaf = Some(leaf.leaf_iter());
                    }
                    PlanNode::Intersection(l, r) => {
                        self.tasks.push(IterTask::PopGuard);
                        self.tasks.push(IterTask::Visit(l));
                        self.guards.push((r, true));
                    }
                    PlanNode::Difference(l, r) => {
                        self.tasks.push(IterTask::PopGuard);
                        self.tasks.push(IterTask::Visit(l));
                        self.guards.push((r, false));
                    }
                    PlanNode::Union(l, r) => {
                        self.tasks.push(IterTask::PopGuard);
                        self.tasks.push(IterTask::Visit(r));
                        self.tasks.push(IterTask::PushGuard(l, false));
                        self.tasks.push(IterTask::Visit(l));
                    }
                    PlanNode::SymmetricDifference(l, r) => {
                        self.tasks.push(IterTask::PopGuard);
                        self.tasks.push(IterTask::Visit(r));
                        self.tasks.push(IterTask::PushGuard(l, false));
                        self.tasks.push(IterTask::PopGuard);
                        self.tasks.push(IterTask::Visit(l));
                        self.guards.push((r, false));
                    }
                },
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }
        self.remaining.to_size_hint()
    }
}

/// Executable borrowed set-expression plan produced by [`ComputedPlanBuilder`]
/// together with its [`RewriteReceipt`] and propagated [`SetFacts`].
///
/// Evaluates membership and iteration iteratively without recursion, uses O(1)
/// empty and single-leaf fast paths, and preserves `[SET-REP]` representatives
/// whenever simplified under [`ObservationProfile::RepresentativePreserving`].
/// Never implements [`SnapshotValue`](crate::SnapshotValue).
pub struct ComputedSetPlan<'a, T, Q: ?Sized = T> {
    nodes: Box<[PlanNode]>,
    leaves: Box<[&'a dyn ComputedLeaf<T, Q>]>,
    root: usize,
    facts: SetFacts,
    receipt: RewriteReceipt,
}

impl<T, Q: ?Sized> fmt::Debug for ComputedSetPlan<'_, T, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComputedSetPlan")
            .field("live_nodes", &self.receipt.simplified_nodes)
            .field("facts", &self.facts)
            .field("receipt", &self.receipt)
            .finish()
    }
}

impl<'a, T, Q: ?Sized> ComputedSetPlan<'a, T, Q> {
    /// Sound propagated [`SetFacts`] at the plan root.
    #[inline]
    pub const fn facts(&self) -> SetFacts {
        self.facts
    }

    /// Sound cardinality bounds at the plan root.
    #[inline]
    pub const fn bounds(&self) -> CountBounds {
        self.facts.bounds()
    }

    /// Optimization [`RewriteReceipt`] recording all fired `REWRITE-*` rules.
    #[inline]
    pub const fn receipt(&self) -> &RewriteReceipt {
        &self.receipt
    }

    /// Heap bytes occupied by this plan's node and leaf tables (excluding
    /// borrowed source sets).
    #[inline]
    pub fn workspace_bytes(&self) -> usize {
        self.nodes.len() * size_of::<PlanNode>()
            + self.leaves.len() * size_of::<&'a dyn ComputedLeaf<T, Q>>()
    }

    /// Test membership of `query` iteratively without recursion, using O(1)
    /// empty and single-leaf fast paths.
    #[inline]
    pub fn contains(&self, query: &Q) -> bool {
        if self.facts.is_known_empty() {
            return false;
        }
        eval_contains(&self.nodes, &self.leaves, self.root, query)
    }

    /// Start a fresh independent fused iterative iterator over surviving
    /// members.
    #[inline]
    pub fn iter(&self) -> ComputedSetPlanIter<'_, 'a, T, Q>
    where
        T: Borrow<Q>,
    {
        ComputedSetPlanIter {
            core: PlanIterCore::new(
                &self.nodes,
                &self.leaves,
                self.root,
                self.facts.bounds(),
                self.facts.is_known_empty(),
            ),
        }
    }

    /// Return `true` if empty, short-circuiting in O(1) when [`SetFacts`]
    /// settles emptiness.
    #[inline]
    pub fn is_empty(&self) -> bool
    where
        T: Borrow<Q>,
    {
        if self.facts.is_known_empty() {
            return true;
        }
        if self.facts.is_known_non_empty() {
            return false;
        }
        self.iter().next().is_none()
    }

    /// Count surviving members using checked `u128` arithmetic, returning in
    /// O(1) when exact cardinality is already proven.
    ///
    /// # Errors
    /// Returns [`CountOverflow::ExceedsU128`] if enumeration overflows `u128`.
    pub fn try_count(&self) -> Result<u128, CountOverflow>
    where
        T: Borrow<Q>,
    {
        if let Some(exact) = self.facts.exact_cardinality() {
            return Ok(exact);
        }
        let mut total: u128 = 0;
        for _ in self {
            total = total.checked_add(1).ok_or(CountOverflow::ExceedsU128)?;
        }
        Ok(total)
    }

    /// Count surviving members and convert the exact `u128` count into `usize`.
    ///
    /// # Errors
    /// Returns [`CountOverflow`] if the count exceeds `u128::MAX` or
    /// `usize::MAX`.
    pub fn try_count_usize(&self) -> Result<usize, CountOverflow>
    where
        T: Borrow<Q>,
    {
        let count = self.try_count()?;
        usize::try_from(count).map_err(|_| CountOverflow::ExceedsUsize { count })
    }

    /// Test `self ⊆ other`.
    pub fn is_subset(&self, other: &Self) -> bool
    where
        T: Borrow<Q>,
    {
        if self.facts.is_known_empty() {
            return true;
        }
        if let Some(other_upper) = other.facts.bounds().upper()
            && self.facts.bounds().lower() > other_upper
        {
            return false;
        }
        self.iter().all(|item| other.contains(item.borrow()))
    }

    /// Test `self ∩ other = ∅`.
    pub fn is_disjoint(&self, other: &Self) -> bool
    where
        T: Borrow<Q>,
    {
        if self.facts.is_known_empty() || other.facts.is_known_empty() {
            return true;
        }
        self.iter().all(|item| !other.contains(item.borrow()))
    }

    /// Materialize the plan's surviving members into a canonical
    /// [`FrozenOrderedSet`], skipping sorting when [`SetFacts::is_sorted_ascending`]
    /// is proven.
    #[must_use]
    pub fn materialize_ordered(&self) -> FrozenOrderedSet<T>
    where
        T: Borrow<Q> + Ord + Clone,
    {
        if self.facts.is_known_empty() {
            return FrozenOrderedSet::default();
        }
        if self.facts.is_sorted_ascending() {
            let cap = self
                .facts
                .exact_cardinality()
                .and_then(|c| usize::try_from(c).ok())
                .unwrap_or(0);
            let mut out = Vec::with_capacity(cap);
            out.extend(self.iter().cloned());
            return FrozenOrderedSet {
                items: out.into_boxed_slice(),
            };
        }
        self.iter().cloned().collect()
    }
}

impl<T, Q: ?Sized> ElementType for ComputedSetPlan<'_, T, Q> {
    type Item = T;
}

impl<T, Q: ?Sized> SetContains<Q> for ComputedSetPlan<'_, T, Q> {
    #[inline]
    fn contains(&self, query: &Q) -> bool {
        Self::contains(self, query)
    }
}

impl<T, Q: ?Sized> BatchContains<Q> for ComputedSetPlan<'_, T, Q> {}

/// Fused iterative borrowing iterator over a [`ComputedSetPlan`].
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct ComputedSetPlanIter<'e, 'a, T, Q: ?Sized = T> {
    core: PlanIterCore<'e, 'a, T, Q>,
}

impl<T, Q: ?Sized> fmt::Debug for ComputedSetPlanIter<'_, '_, T, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComputedSetPlanIter")
            .field("pending_tasks", &self.core.tasks.len())
            .field("active_guards", &self.core.guards.len())
            .field("done", &self.core.done)
            .finish_non_exhaustive()
    }
}

impl<'e, T, Q> Iterator for ComputedSetPlanIter<'e, '_, T, Q>
where
    T: Borrow<Q>,
    Q: ?Sized,
{
    type Item = &'e T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.core.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.core.size_hint()
    }
}

impl<T: Borrow<Q>, Q: ?Sized> FusedIterator for ComputedSetPlanIter<'_, '_, T, Q> {}

impl<'e, 'a, T: Borrow<Q>, Q: ?Sized> IntoIterator for &'e ComputedSetPlan<'a, T, Q> {
    type Item = &'e T;
    type IntoIter = ComputedSetPlanIter<'e, 'a, T, Q>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
