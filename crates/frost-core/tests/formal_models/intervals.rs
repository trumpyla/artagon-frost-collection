//! Finite cut and point models for interval laws in docs/design/algebra/intervals.md.

use core::cmp::Ordering::{Equal, Greater, Less};

pub(super) const POINTS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Span {
    pub(super) lo: u8,
    pub(super) hi: u8,
}

impl Span {
    pub(super) const EMPTY: Self = Self { lo: 0, hi: 0 };

    pub(super) fn new(lo: u8, hi: u8) -> Self {
        if lo < hi {
            Self { lo, hi }
        } else {
            Self::EMPTY
        }
    }

    pub(super) fn contains(self, point: u8) -> bool {
        self.lo <= point && point < self.hi
    }

    pub(super) fn is_empty(self) -> bool {
        self.lo == self.hi
    }

    pub(super) fn points(self) -> u16 {
        (self.lo..self.hi).map(|p| 1 << p).sum()
    }
}

pub(super) fn spans(points: u8) -> impl Iterator<Item = Span> {
    (0..points).flat_map(move |lo| (lo + 1..=points).map(move |hi| Span::new(lo, hi)))
}

fn coalesce(mut input: Vec<Span>, join_touching: bool) -> Vec<Span> {
    input.sort_unstable();
    let mut out: Vec<Span> = Vec::new();
    for span in input.into_iter().filter(|span| !span.is_empty()) {
        if let Some(last) = out.last_mut()
            && (last.hi > span.lo || (join_touching && last.hi == span.lo))
        {
            last.hi = last.hi.max(span.hi);
        } else {
            out.push(span);
        }
    }
    out
}

fn maximal_runs(points: u16) -> Vec<Span> {
    let has = |point: u8| points & (1 << point) != 0;
    let starts = (0..POINTS).filter(|&p| has(p) && (p == 0 || !has(p - 1)));
    starts
        .map(|lo| Span::new(lo, (lo + 1..POINTS).find(|&p| !has(p)).unwrap_or(POINTS)))
        .collect()
}

#[test]
fn disjoint_cuts_are_maximal_and_preserve_boolean_denotation() {
    let check = |normalize: fn(Vec<Span>) -> Vec<Span>| {
        let all = [Span::EMPTY]
            .into_iter()
            .chain(spans(POINTS))
            .collect::<Vec<_>>();
        all.iter().all(|&a| {
            all.iter().all(|&b| {
                all.iter().all(|&c| {
                    normalize(vec![c, a, b]) == maximal_runs(a.points() | b.points() | c.points())
                })
            })
        })
    };
    assert!(check(|input| coalesce(input, true)));
    assert!(!check(|input| coalesce(input, false)));

    for a in 0u16..1 << POINTS {
        let left = maximal_runs(a);
        for b in 0u16..1 << POINTS {
            let right = maximal_runs(b);
            let combine = |op: fn(bool, bool) -> bool| {
                coalesce(
                    (0..POINTS)
                        .filter(|&p| {
                            op(
                                left.iter().any(|iv| iv.contains(p)),
                                right.iter().any(|iv| iv.contains(p)),
                            )
                        })
                        .map(|p| Span::new(p, p + 1))
                        .collect(),
                    true,
                )
            };
            assert_eq!(combine(|l, r| l || r), maximal_runs(a | b));
            assert_eq!(combine(|l, r| l && r), maximal_runs(a & b));
            assert_eq!(combine(|l, r| l && !r), maximal_runs(a & !b));
            assert_eq!(combine(|l, r| l ^ r), maximal_runs(a ^ b));
            assert_eq!(combine(|l, _| !l), maximal_runs(((1 << POINTS) - 1) ^ a));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Allen {
    Before,
    Meets,
    Overlaps,
    Starts,
    During,
    Finishes,
    Equals,
    FinishedBy,
    Contains,
    StartedBy,
    OverlappedBy,
    MetBy,
    After,
}

const RELATIONS: [Allen; 13] = [
    Allen::Before,
    Allen::Meets,
    Allen::Overlaps,
    Allen::Starts,
    Allen::During,
    Allen::Finishes,
    Allen::Equals,
    Allen::FinishedBy,
    Allen::Contains,
    Allen::StartedBy,
    Allen::OverlappedBy,
    Allen::MetBy,
    Allen::After,
];

fn from_cuts(a: Span, b: Span) -> Option<Allen> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    Some(match (a.hi.cmp(&b.lo), b.hi.cmp(&a.lo)) {
        (Less, _) => Allen::Before,
        (Equal, _) => Allen::Meets,
        (_, Less) => Allen::After,
        (_, Equal) => Allen::MetBy,
        _ => match (a.lo.cmp(&b.lo), a.hi.cmp(&b.hi)) {
            (Less, Less) => Allen::Overlaps,
            (Equal, Less) => Allen::Starts,
            (Greater, Less) => Allen::During,
            (Greater, Equal) => Allen::Finishes,
            (Equal, Equal) => Allen::Equals,
            (Less, Equal) => Allen::FinishedBy,
            (Less, Greater) => Allen::Contains,
            (Equal, Greater) => Allen::StartedBy,
            (Greater, Greater) => Allen::OverlappedBy,
        },
    })
}

fn member_relations(a: u16, b: u16) -> Vec<Allen> {
    if a == 0 || b == 0 {
        return Vec::new();
    }
    let first_a = a.trailing_zeros();
    let first_b = b.trailing_zeros();
    let last_a = a.ilog2();
    let last_b = b.ilog2();
    let intersects = a & b != 0;
    [
        last_a + 1 < first_b,
        last_a + 1 == first_b,
        intersects && first_a < first_b && last_a < last_b,
        a != b && first_a == first_b && a & b == a,
        first_a > first_b && last_a < last_b,
        a != b && last_a == last_b && a & b == a,
        a == b,
        a != b && last_a == last_b && a & b == b,
        first_a < first_b && last_a > last_b,
        a != b && first_a == first_b && a & b == b,
        intersects && first_a > first_b && last_a > last_b,
        last_b + 1 == first_a,
        last_b + 1 < first_a,
    ]
    .into_iter()
    .zip(RELATIONS)
    .filter_map(|(applies, rel)| applies.then_some(rel))
    .collect()
}

fn matches_partition(classify: fn(Span, Span) -> Option<Allen>, model: &[Span]) -> bool {
    let mut seen = 0u16;
    for &a in model {
        for &b in model {
            let relations = member_relations(a.points(), b.points());
            let Some(actual) = classify(a, b) else {
                if !relations.is_empty() {
                    return false;
                }
                continue;
            };
            let converse = RELATIONS[12 - actual as usize];
            if relations != [actual]
                || classify(b, a) != Some(converse)
                || RELATIONS[12 - converse as usize] != actual
            {
                return false;
            }
            seen |= 1 << actual as u8;
        }
    }
    seen == (1 << RELATIONS.len()) - 1
}

#[test]
fn allen_partition_and_converse_match_discrete_and_dense_witnesses() {
    let discrete: Vec<_> = [Span::EMPTY].into_iter().chain(spans(POINTS)).collect();

    // Even slots are endpoints and odd slots witness open gaps. Adjacent
    // sampled endpoints always leave a midpoint; this is not a DenseDomain.
    let mut dense = vec![Span::EMPTY];
    for lo in [0, 2, 4, 6] {
        for hi in [0, 2, 4, 6] {
            for left_open in [0, 1] {
                for right_closed in [0, 1] {
                    dense.push(Span::new(lo + left_open, hi + right_closed));
                }
            }
        }
    }

    for model in [&discrete, &dense] {
        assert!(matches_partition(from_cuts, model));
        assert!(!matches_partition(
            |a, b| match from_cuts(a, b) {
                Some(Allen::Before) => Some(Allen::Meets),
                Some(Allen::Meets) => Some(Allen::Before),
                rel => rel,
            },
            model
        ));
    }
}
