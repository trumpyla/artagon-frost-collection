//! Finite specifications of labeled interval queries, depth and identity.

use core::num::NonZeroU64;
use std::collections::BTreeMap;

use super::intervals::{POINTS, Span, spans};

type Records = BTreeMap<NonZeroU64, (Span, u8)>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Live {
    records: Records,
    next: Option<NonZeroU64>,
}

impl Live {
    fn new() -> Self {
        Self {
            records: BTreeMap::new(),
            next: NonZeroU64::new(1),
        }
    }

    fn insert(&mut self, span: Span, label: u8) -> Option<NonZeroU64> {
        if span.is_empty() {
            return None;
        }
        let id = self.next?;
        self.records.insert(id, (span, label));
        self.next = id.get().checked_add(1).and_then(NonZeroU64::new);
        Some(id)
    }

    fn freeze(self) -> Frozen {
        Frozen {
            records: self.records.into_iter().collect(),
            next: self.next,
        }
    }
}

#[derive(Debug)]
struct Frozen {
    records: Vec<(NonZeroU64, (Span, u8))>,
    next: Option<NonZeroU64>,
}

impl Frozen {
    fn thaw(self) -> Live {
        Live {
            records: self.records.into_iter().collect(),
            next: self.next,
        }
    }
}

#[derive(Clone, Copy)]
enum Query {
    Stab(u8),
    Overlap(Span),
    Inside(Span),
    Cover(Span),
}

fn uses_cuts(query: Query, iv: Span) -> bool {
    match query {
        Query::Stab(point) => iv.contains(point),
        Query::Overlap(q) => !q.is_empty() && iv.lo < q.hi && q.lo < iv.hi,
        Query::Inside(q) => !q.is_empty() && q.lo <= iv.lo && iv.hi <= q.hi,
        Query::Cover(q) => q.is_empty() || (iv.lo <= q.lo && q.hi <= iv.hi),
    }
}

fn uses_membership(query: Query, span: Span) -> bool {
    let members = span.points();
    match query {
        Query::Stab(point) => members & (1 << point) != 0,
        Query::Overlap(q) => members & q.points() != 0,
        Query::Inside(q) => members & !q.points() == 0,
        Query::Cover(q) => q.points() & !members == 0,
    }
}

fn query_matches(
    tree: &Frozen,
    query: Query,
    matches: fn(Query, Span) -> bool,
) -> Vec<(NonZeroU64, (Span, u8))> {
    tree.records
        .iter()
        .copied()
        .filter(|&(_, (span, _))| matches(query, span))
        .collect()
}

fn depths(tree: &Frozen, merge_equal: bool) -> Vec<(Span, i32)> {
    let mut events = [0i32; (POINTS + 1) as usize];
    for &(_, (span, _)) in &tree.records {
        events[usize::from(span.lo)] += 1;
        events[usize::from(span.hi)] -= 1;
    }
    let mut out: Vec<(Span, i32)> = Vec::new();
    let mut depth = 0;
    for p in 0..POINTS {
        depth += events[usize::from(p)];
        if depth == 0 {
            continue;
        }
        if let Some((last, count)) = out.last_mut()
            && merge_equal
            && *count == depth
            && last.hi == p
        {
            last.hi = p + 1;
        } else {
            out.push((Span::new(p, p + 1), depth));
        }
    }
    out
}

fn depth_is_maximal(tree: &Frozen, runs: &[(Span, i32)]) -> bool {
    (0..POINTS).all(|p| {
        let at_p = |span: Span| span.points() & (1 << p) != 0;
        let expected =
            i32::try_from(tree.records.iter().filter(|(_, (iv, _))| at_p(*iv)).count()).unwrap();
        runs.iter()
            .filter(|(span, _)| at_p(*span))
            .map(|&(_, depth)| depth)
            .sum::<i32>()
            == expected
    }) && runs
        .iter()
        .all(|(span, depth)| !span.is_empty() && *depth > 0)
        && runs
            .windows(2)
            .all(|w| w[0].0.hi <= w[1].0.lo && (w[0].0.hi != w[1].0.lo || w[0].1 != w[1].1))
}

#[test]
fn labeled_tree_queries_and_depth_agree_with_point_models() {
    let all: Vec<_> = [Span::EMPTY].into_iter().chain(spans(POINTS)).collect();
    let queries: Vec<_> = (0..POINTS)
        .map(Query::Stab)
        .chain(all.iter().flat_map(|&span| {
            [
                Query::Overlap(span),
                Query::Inside(span),
                Query::Cover(span),
            ]
        }))
        .collect();
    let check_queries = |tree: &Frozen, query_rule| {
        queries
            .iter()
            .all(|&q| query_matches(tree, q, query_rule) == query_matches(tree, q, uses_membership))
    };

    for &a in &all {
        for &b in &all {
            let mut live = Live::new();
            // Identical spans and labels still have separate identities.
            live.insert(a, 0);
            live.insert(b, 0);
            live.insert(b, 1);
            let tree = live.freeze();
            assert!(check_queries(&tree, uses_cuts));
            assert!(depth_is_maximal(&tree, &depths(&tree, true)));
        }
    }

    let mut live = Live::new();
    live.insert(Span::new(0, 2), 7);
    live.insert(Span::new(2, 4), 7);
    let tree = live.freeze();
    assert_eq!(depths(&tree, true), [(Span::new(0, 4), 1)]);
    assert!(!depth_is_maximal(&tree, &depths(&tree, false)));
    assert!(!check_queries(&tree, |query, iv| match query {
        Query::Inside(q) => !q.is_empty() && iv.lo < q.hi && q.lo < iv.hi,
        _ => uses_cuts(query, iv),
    }));
}

#[derive(Clone, Copy)]
enum Step {
    Insert,
    InsertEmpty,
    RemoveFirst,
    Reload,
}

fn matches_histories(reload: fn(Frozen) -> Live) -> bool {
    let steps = [
        Step::Insert,
        Step::InsertEmpty,
        Step::RemoveFirst,
        Step::Reload,
    ];
    let span = Span::new(1, 3);
    let first = NonZeroU64::MIN;
    for history in 0..4usize.pow(5) {
        let mut live = Live::new();
        let mut history = history;
        // The oracle retains a slot for every ID ever issued, even after removal.
        let mut issued = Vec::<Option<u8>>::new();
        for label in 0..5u8 {
            match steps[history % steps.len()] {
                Step::Insert => {
                    issued.push(Some(label));
                    if live.insert(span, label).map(NonZeroU64::get) != Some(issued.len() as u64) {
                        return false;
                    }
                }
                Step::InsertEmpty => {
                    if live.insert(Span::EMPTY, label).is_some() {
                        return false;
                    }
                }
                Step::RemoveFirst => {
                    live.records.remove(&first);
                    if let Some(slot) = issued.first_mut() {
                        *slot = None;
                    }
                }
                Step::Reload => live = reload(live.freeze()),
            }
            let expected = issued.iter().enumerate().filter_map(|(i, value)| {
                value.map(|label| (NonZeroU64::new(i as u64 + 1).unwrap(), (span, label)))
            });
            if !live
                .records
                .iter()
                .map(|(&id, &record)| (id, record))
                .eq(expected)
                || live.next.map(NonZeroU64::get) != Some(issued.len() as u64 + 1)
            {
                return false;
            }
            history /= steps.len();
        }
    }
    true
}

#[test]
fn tree_identity_survives_empty_freeze_thaw_and_exhaustion() {
    assert!(matches_histories(Frozen::thaw));
    assert!(!matches_histories(|frozen| {
        let mut live = frozen.thaw();
        if live.records.is_empty() {
            live.next = Some(NonZeroU64::MIN);
        }
        live
    }));

    let mut live = Live::new();
    live.next = NonZeroU64::new(u64::MAX);
    let last = live.insert(Span::new(1, 3), 0).unwrap();
    assert_eq!(last.get(), u64::MAX);
    live.records.remove(&last);
    let mut live = live.freeze().thaw();
    assert_eq!(live.next, None);
    assert_eq!(live.insert(Span::new(1, 3), 0), None);
}
