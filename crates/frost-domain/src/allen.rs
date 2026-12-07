//! Allen's 13 interval relations, bitset [`RelationSet`], converse involution,
//! and exact 169-cell relational composition table (`[ALLEN-PARTITION]`,
//! `[ALLEN-CONVERSE]`, `[ALLEN-COMPOSE]`).

use core::ops::{BitAnd, BitOr, Not};

/// One of Allen's 13 mutually exclusive, collectively exhaustive relations
/// between two nonempty extensional intervals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Relation {
    /// `self` ends strictly before `other` starts (`self.hi < other.lo`).
    Before = 0,
    /// `self` ends exactly where `other` starts (`self.hi == other.lo`).
    Meets = 1,
    /// `self` starts before `other` and ends strictly inside `other`.
    Overlaps = 2,
    /// `self` and `other` share lower cut and `self` ends strictly before `other`.
    Starts = 3,
    /// `self` lies strictly inside `other` (`other.lo < self.lo && self.hi < other.hi`).
    During = 4,
    /// `self` starts strictly after `other` and shares upper cut with `other`.
    Finishes = 5,
    /// `self` and `other` have identical canonical cuts.
    Equals = 6,
    /// Converse of [`Finishes`](Self::Finishes).
    FinishedBy = 7,
    /// Converse of [`During`](Self::During).
    Contains = 8,
    /// Converse of [`Starts`](Self::Starts).
    StartedBy = 9,
    /// Converse of [`Overlaps`](Self::Overlaps).
    OverlappedBy = 10,
    /// Converse of [`Meets`](Self::Meets).
    MetBy = 11,
    /// Converse of [`Before`](Self::Before).
    After = 12,
}

impl Relation {
    /// All 13 relations in canonical discriminant order `0..13`.
    pub const ALL: [Self; 13] = [
        Self::Before,
        Self::Meets,
        Self::Overlaps,
        Self::Starts,
        Self::During,
        Self::Finishes,
        Self::Equals,
        Self::FinishedBy,
        Self::Contains,
        Self::StartedBy,
        Self::OverlappedBy,
        Self::MetBy,
        Self::After,
    ];

    #[inline]
    const fn from_index(idx: u8) -> Self {
        match idx {
            0 => Self::Before,
            1 => Self::Meets,
            2 => Self::Overlaps,
            3 => Self::Starts,
            4 => Self::During,
            5 => Self::Finishes,
            6 => Self::Equals,
            7 => Self::FinishedBy,
            8 => Self::Contains,
            9 => Self::StartedBy,
            10 => Self::OverlappedBy,
            11 => Self::MetBy,
            _ => Self::After,
        }
    }

    /// Returns the converse relation: if `a.relate(b) == Some(r)`, then
    /// `b.relate(a) == Some(r.converse())` (`[ALLEN-CONVERSE]`).
    #[inline]
    #[must_use]
    pub const fn converse(self) -> Self {
        Self::from_index(12 - (self as u8))
    }

    /// Single-element bitmask for `self`.
    #[inline]
    #[must_use]
    pub const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    /// Returns the set of all possible relations between `A` and `C` given
    /// `A self B` and `B rhs C` (`[ALLEN-COMPOSE]`).
    #[inline]
    #[must_use]
    pub const fn compose(self, rhs: Self) -> RelationSet {
        RelationSet(COMPOSE_TABLE[self as usize][rhs as usize])
    }
}

/// Bitset of Allen [`Relation`]s backed by a `u16`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct RelationSet(u16);

const ALL_MASK: u16 = (1u16 << 13) - 1;
const DISJOINT_MASK: u16 =
    Relation::Before.bit() | Relation::Meets.bit() | Relation::MetBy.bit() | Relation::After.bit();

impl RelationSet {
    /// Empty set of relations.
    pub const EMPTY: Self = Self(0);
    /// All 13 Allen relations.
    pub const ALL: Self = Self(ALL_MASK);
    /// Disjoint relations: `Before | Meets | MetBy | After`.
    pub const DISJOINT: Self = Self(DISJOINT_MASK);
    /// Intersecting relations: `ALL & !DISJOINT`.
    pub const INTERSECTS: Self = Self(ALL_MASK & !DISJOINT_MASK);

    /// Singleton set containing only `relation`.
    #[inline]
    #[must_use]
    pub const fn singleton(relation: Relation) -> Self {
        Self(relation.bit())
    }

    /// Constructs from raw 13-bit mask (high bits masked off).
    #[inline]
    #[must_use]
    pub const fn from_bits_truncate(bits: u16) -> Self {
        Self(bits & ALL_MASK)
    }

    /// Underlying 13-bit mask.
    #[inline]
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// `true` iff no relation is present.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Number of relations in this set (`0..=13`).
    #[inline]
    #[must_use]
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// `true` iff `relation` is a member of this set.
    #[inline]
    #[must_use]
    pub const fn contains(self, relation: Relation) -> bool {
        (self.0 & relation.bit()) != 0
    }

    /// Inserts `relation` into this set.
    #[inline]
    pub fn insert(&mut self, relation: Relation) {
        self.0 |= relation.bit();
    }

    /// Pointwise converse of every relation in this set.
    #[inline]
    #[must_use]
    pub const fn converse(self) -> Self {
        let mut out = 0u16;
        let mut i = 0u8;
        while i < 13 {
            let r = Relation::from_index(i);
            if (self.0 & r.bit()) != 0 {
                out |= r.converse().bit();
            }
            i += 1;
        }
        Self(out)
    }

    /// Pointwise relational composition `{ r1 ∘ r2 | r1 in self, r2 in rhs }`.
    #[inline]
    #[must_use]
    pub const fn compose(self, rhs: Self) -> Self {
        let mut out = 0u16;
        let mut i = 0usize;
        while i < 13 {
            if (self.0 & (1u16 << i)) != 0 {
                let mut j = 0usize;
                while j < 13 {
                    if (rhs.0 & (1u16 << j)) != 0 {
                        out |= COMPOSE_TABLE[i][j];
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        Self(out)
    }

    /// Iterates relations in canonical discriminant order.
    #[inline]
    pub fn iter(self) -> RelationSetIter {
        RelationSetIter(self.0)
    }
}

impl From<Relation> for RelationSet {
    #[inline]
    fn from(r: Relation) -> Self {
        Self::singleton(r)
    }
}

impl BitOr for RelationSet {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOr<Relation> for RelationSet {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Relation) -> Self {
        Self(self.0 | rhs.bit())
    }
}

impl BitOr for Relation {
    type Output = RelationSet;
    #[inline]
    fn bitor(self, rhs: Self) -> RelationSet {
        RelationSet(self.bit() | rhs.bit())
    }
}

impl BitAnd for RelationSet {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl Not for RelationSet {
    type Output = Self;
    #[inline]
    fn not(self) -> Self {
        Self((!self.0) & ALL_MASK)
    }
}

impl IntoIterator for RelationSet {
    type Item = Relation;
    type IntoIter = RelationSetIter;
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the [`Relation`] members of a [`RelationSet`].
#[derive(Clone, Debug)]
pub struct RelationSetIter(u16);

impl Iterator for RelationSetIter {
    type Item = Relation;

    #[inline]
    fn next(&mut self) -> Option<Relation> {
        if self.0 == 0 {
            return None;
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "trailing_zeros of nonzero u16 is at most 15"
        )]
        let bit = self.0.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        Some(Relation::from_index(bit))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.0.count_ones() as usize;
        (len, Some(len))
    }
}

impl ExactSizeIterator for RelationSetIter {}
impl core::iter::FusedIterator for RelationSetIter {}

const B: u16 = Relation::Before.bit();
const M: u16 = Relation::Meets.bit();
const O: u16 = Relation::Overlaps.bit();
const S: u16 = Relation::Starts.bit();
const D: u16 = Relation::During.bit();
const F: u16 = Relation::Finishes.bit();
const E: u16 = Relation::Equals.bit();
const FI: u16 = Relation::FinishedBy.bit();
const DI: u16 = Relation::Contains.bit();
const SI: u16 = Relation::StartedBy.bit();
const OI: u16 = Relation::OverlappedBy.bit();
const MI: u16 = Relation::MetBy.bit();
const BI: u16 = Relation::After.bit();
const ALL: u16 = ALL_MASK;
const CONCUR: u16 = O | S | D | F | E | FI | DI | SI | OI;

/// Exact 13x13 Allen interval relation composition table.
///
/// Order of rows and columns: `[B, M, O, S, D, F, E, Fi, Di, Si, Oi, Mi, Bi]`.
const COMPOSE_TABLE: [[u16; 13]; 13] = [
    // Before (B)
    [
        B,
        B,
        B,
        B,
        B | M | O | S | D,
        B | M | O | S | D,
        B,
        B,
        B,
        B,
        B | M | O | S | D,
        B | M | O | S | D,
        ALL,
    ],
    // Meets (M)
    [
        B,
        B,
        B,
        M,
        O | S | D,
        O | S | D,
        M,
        B,
        B,
        M,
        O | S | D,
        F | E | FI,
        DI | SI | OI | MI | BI,
    ],
    // Overlaps (O)
    [
        B,
        B,
        B | M | O,
        O,
        O | S | D,
        O | S | D,
        O,
        B | M | O,
        B | M | O | FI | DI,
        O | FI | DI,
        CONCUR,
        DI | SI | OI,
        DI | SI | OI | MI | BI,
    ],
    // Starts (S)
    [
        B,
        B,
        B | M | O,
        S,
        D,
        D,
        S,
        B | M | O,
        B | M | O | FI | DI,
        S | E | SI,
        D | F | OI,
        MI,
        BI,
    ],
    // During (D)
    [
        B,
        B,
        B | M | O | S | D,
        D,
        D,
        D,
        D,
        B | M | O | S | D,
        ALL,
        D | F | OI | MI | BI,
        D | F | OI | MI | BI,
        BI,
        BI,
    ],
    // Finishes (F)
    [
        B,
        M,
        O | S | D,
        D,
        D,
        F,
        F,
        F | E | FI,
        DI | SI | OI | MI | BI,
        OI | MI | BI,
        OI | MI | BI,
        BI,
        BI,
    ],
    // Equals (E)
    [B, M, O, S, D, F, E, FI, DI, SI, OI, MI, BI],
    // FinishedBy (Fi)
    [
        B,
        M,
        O,
        O,
        O | S | D,
        F | E | FI,
        FI,
        FI,
        DI,
        DI,
        DI | SI | OI,
        DI | SI | OI,
        DI | SI | OI | MI | BI,
    ],
    // Contains (Di)
    [
        B | M | O | FI | DI,
        O | FI | DI,
        O | FI | DI,
        O | FI | DI,
        CONCUR,
        DI | SI | OI,
        DI,
        DI,
        DI,
        DI,
        DI | SI | OI,
        DI | SI | OI,
        DI | SI | OI | MI | BI,
    ],
    // StartedBy (Si)
    [
        B | M | O | FI | DI,
        O | FI | DI,
        O | FI | DI,
        S | E | SI,
        D | F | OI,
        OI,
        SI,
        DI,
        DI,
        SI,
        OI,
        MI,
        BI,
    ],
    // OverlappedBy (Oi)
    [
        B | M | O | FI | DI,
        O | FI | DI,
        CONCUR,
        D | F | OI,
        D | F | OI,
        OI,
        OI,
        DI | SI | OI,
        DI | SI | OI | MI | BI,
        OI | MI | BI,
        OI | MI | BI,
        BI,
        BI,
    ],
    // MetBy (Mi)
    [
        B | M | O | FI | DI,
        S | E | SI,
        D | F | OI,
        D | F | OI,
        D | F | OI,
        MI,
        MI,
        MI,
        BI,
        BI,
        BI,
        BI,
        BI,
    ],
    // After (Bi)
    [
        ALL,
        D | F | OI | MI | BI,
        D | F | OI | MI | BI,
        D | F | OI | MI | BI,
        D | F | OI | MI | BI,
        BI,
        BI,
        BI,
        BI,
        BI,
        BI,
        BI,
        BI,
    ],
];
