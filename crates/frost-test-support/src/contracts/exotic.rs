//! Exotic structure (`X`) conformance runners and macros:
//!
//! - General query/relation runner (`assert_frost_queries!`)
//! - Approximate membership queries (`assert_amq!`)
//! - Checked prefiltered exact reads (`assert_prefiltered!`)
//! - Keyless static functions (`assert_static_fn!`)
//! - Succinct rank/select bitsets (`assert_rank_select!`)
//! - Longest-prefix-match tables (`assert_lpm!`)
//! - Disjoint interval sets and maps (`assert_interval!`)
//! - Compressed byte/UTF-8 prefix tries (`assert_prefix!`)

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use crate::contracts::{ContractScope, assert_inherent_trait_parity};
use crate::fpr_bounds::FprBounds;
use crate::trackers::DropTracker;

/// General query-relation runner (`X`) evaluating a collection across named
/// fixtures and query streams against an independent model and an explicit
/// relation predicate (exact, unordered, one-sided, or bounded).
///
/// # Panics
///
/// Panics if `relation` returns `Err(reason)` for any fixture/query pair.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_queries_contract<Fix, C, Q, Obs, Mod, Build, Queries, QueryFn, ModelFn, RelFn>(
    scope: &ContractScope,
    step: &str,
    fixtures: &[(&str, Fix)],
    mut build: Build,
    mut queries: Queries,
    mut query_inherent: QueryFn,
    mut query_ufcs: impl FnMut(&C, &Q) -> Obs,
    mut model: ModelFn,
    mut relation: RelFn,
) where
    Q: Debug,
    Obs: PartialEq + Debug,
    Build: FnMut(&Fix) -> C,
    Queries: FnMut(&Fix) -> Vec<Q>,
    QueryFn: FnMut(&C, &Q) -> Obs,
    ModelFn: FnMut(&Fix, &Q) -> Mod,
    RelFn: FnMut(&Q, &Obs, &Mod) -> Result<(), String>,
{
    for (fix_name, fixture) in fixtures {
        let candidate = build(fixture);
        let qs = queries(fixture);
        let ctx = scope.label(qs.len(), step, fix_name);
        for (idx, q) in qs.iter().enumerate() {
            let obs_i = query_inherent(&candidate, q);
            let obs_t = query_ufcs(&candidate, q);
            assert_inherent_trait_parity(&ctx, "query", &obs_i, &obs_t);
            let expected = model(fixture, q);
            if let Err(reason) = relation(q, &obs_i, &expected) {
                panic!("{ctx}: query {idx} ({q:?}) violated relation: {reason}");
            }
        }
    }
}

/// Verify an approximate membership filter (`MayContain`) contract (`[FILTER-NO-FN]`):
///
/// - Empty filter has `exact_len() == 0` and probes `false` on every query.
/// - Non-empty filter has `exact_len()` equal to the distinct member count
///   (with inherent vs UFCS parity).
/// - Every inserted member probes `true` (zero false negatives) via both
///   inherent and UFCS dispatch.
/// - When `fpr_envelope` is `Some((bounds, bits_per_key))`, checks observed
///   false positives on `absent_probes` and `bits_per_key` against [`FprBounds`].
///
/// # Panics
///
/// Panics on any false negative, non-empty empty-filter response, cardinality
/// mismatch, inherent/UFCS divergence, or FPR/space envelope failure.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_amq_contract<K, F, Build, LenI, LenT, ProbeI, ProbeT>(
    scope: &ContractScope,
    members: &[K],
    absent_probes: &[K],
    fpr_envelope: Option<(FprBounds, f64)>,
    mut build: Build,
    mut inherent_exact_len: LenI,
    mut trait_exact_len: LenT,
    mut inherent_may_contain: ProbeI,
    mut trait_may_contain: ProbeT,
) where
    K: Ord + Debug,
    Build: FnMut(&[K]) -> F,
    LenI: FnMut(&F) -> usize,
    LenT: FnMut(&F) -> usize,
    ProbeI: FnMut(&F, &K) -> bool,
    ProbeT: FnMut(&F, &K) -> bool,
{
    // 1. Empty filter must report exact_len == 0 and always return false.
    {
        let empty = build(&[]);
        let ctx = scope.label(0, "amq", "empty");
        let li = inherent_exact_len(&empty);
        let lt = trait_exact_len(&empty);
        assert_inherent_trait_parity(&ctx, "exact_len", &li, &lt);
        assert_eq!(li, 0, "{ctx}: empty filter must report exact_len == 0");
        for q in absent_probes.iter().chain(members.iter()).take(32) {
            let pi = inherent_may_contain(&empty, q);
            let pt = trait_may_contain(&empty, q);
            assert_inherent_trait_parity(&ctx, "may_contain", &pi, &pt);
            assert!(
                !pi,
                "{ctx}: empty filter returned true (false positive) for {q:?}"
            );
        }
    }

    // 2. Populated filter: distinct exact_len, zero false negatives, optional FPR envelope.
    let distinct_members: BTreeSet<&K> = members.iter().collect();
    let expected_len = distinct_members.len();
    let ctx = scope.label(expected_len, "amq", "populated");
    let filter = build(members);

    let li = inherent_exact_len(&filter);
    let lt = trait_exact_len(&filter);
    assert_inherent_trait_parity(&ctx, "exact_len", &li, &lt);
    assert_eq!(
        li, expected_len,
        "{ctx}: exact_len must equal distinct member count"
    );

    let mut false_negatives = 0usize;
    for member in members {
        let pi = inherent_may_contain(&filter, member);
        let pt = trait_may_contain(&filter, member);
        assert_inherent_trait_parity(&ctx, "may_contain", &pi, &pt);
        if !pi {
            false_negatives += 1;
        }
    }
    assert_eq!(
        false_negatives, 0,
        "{ctx}: [FILTER-NO-FN] violated with {false_negatives} false negative(s)"
    );

    let mut false_positives = 0usize;
    for probe in absent_probes {
        let pi = inherent_may_contain(&filter, probe);
        let pt = trait_may_contain(&filter, probe);
        assert_inherent_trait_parity(&ctx, "may_contain", &pi, &pt);
        if pi && !distinct_members.contains(probe) {
            false_positives += 1;
        }
    }

    if let Some((bounds, bits_per_key)) = fpr_envelope {
        bounds.assert_valid(false_negatives, false_positives, bits_per_key);
    }
}

/// Verify checked `Prefiltered` exact-read wrapper contracts:
///
/// 1. With an always-positive legal filter, every absent key is still rejected
///    by the exact inner collection and every member returns its exact value.
/// 2. With a real/normal filter, exact membership/lookup matches the model on
///    every member and absent probe.
/// 3. Checked composition with an incomplete (false-negative) filter rejects
///    the pair and returns BOTH move-only tracked inputs with `(n, 0)` drops
///    before release and `(0, n)` after release.
///
/// # Panics
///
/// Panics if any exact lookup diverges, if an incomplete filter is admitted, or
/// if rejected composition drops/leaks either input.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_prefiltered_contract<
    K,
    V,
    PF,
    InF,
    InE,
    Err,
    BuildPos,
    BuildReal,
    Lookup,
    TryIncomplete,
>(
    scope: &ContractScope,
    members: &[(K, V)],
    absent: &[K],
    mut build_always_positive: BuildPos,
    mut build_real: BuildReal,
    mut lookup_inherent: Lookup,
    mut lookup_ufcs: impl FnMut(&PF, &K) -> Option<V>,
    mut make_incomplete_pair: impl FnMut(&DropTracker) -> (InF, InE),
    mut try_from_incomplete: TryIncomplete,
) where
    K: Ord + Debug,
    V: PartialEq + Debug,
    BuildPos: FnMut(&[(K, V)]) -> PF,
    BuildReal: FnMut(&[(K, V)]) -> PF,
    Lookup: FnMut(&PF, &K) -> Option<V>,
    TryIncomplete: FnMut(InF, InE) -> Result<PF, (Err, InF, InE)>,
{
    let model: BTreeMap<&K, &V> = members.iter().map(|(k, v)| (k, v)).collect();
    let n = model.len();

    for (mode, wrapped) in [
        ("always_positive_filter", build_always_positive(members)),
        ("real_filter", build_real(members)),
    ] {
        let ctx = scope.label(n, "prefiltered", mode);
        for (k, v) in &model {
            let got_i = lookup_inherent(&wrapped, k);
            let got_t = lookup_ufcs(&wrapped, k);
            assert_inherent_trait_parity(&ctx, "get", &got_i, &got_t);
            assert_eq!(
                got_i.as_ref(),
                Some(*v),
                "{ctx}: member {k:?} lookup mismatch"
            );
        }
        for k in absent {
            if model.contains_key(k) {
                continue;
            }
            let got_i = lookup_inherent(&wrapped, k);
            let got_t = lookup_ufcs(&wrapped, k);
            assert_inherent_trait_parity(&ctx, "get", &got_i, &got_t);
            assert_eq!(
                got_i, None,
                "{ctx}: absent key {k:?} leaked through prefilter"
            );
        }
    }

    // Checked composition must reject an incomplete filter and return both inputs intact.
    let tracker = DropTracker::default();
    let (bad_filter, inner) = make_incomplete_pair(&tracker);
    let tracked_n = tracker.live();
    let ctx = scope.label(tracked_n, "prefiltered", "incomplete_filter_rejected");
    assert_eq!(tracker.dropped(), 0, "{ctx}: premature drop in setup");
    match try_from_incomplete(bad_filter, inner) {
        Ok(_) => panic!("{ctx}: incomplete filter with false negatives must be rejected"),
        Err((_err, returned_filter, returned_inner)) => {
            assert_eq!(
                tracker.snapshot(),
                (tracked_n, 0),
                "{ctx}: rejection dropped or leaked input parts"
            );
            drop(returned_filter);
            drop(returned_inner);
            tracker.assert_all_dropped(tracked_n);
        }
    }
}

/// Verify keyless `StaticFunction` contracts (`[STATIC-FUNC-DOMAIN]`):
///
/// - Empty static function returns `None` via `eval_if_nonempty` on all probes.
/// - Non-empty static function returns the EXACT associated value for every
///   inserted member (inherent + UFCS parity).
/// - For non-member queries on a non-empty static function, the returned value
///   MUST belong to the stored value set (never panicking or returning an
///   out-of-domain value, while never treating the result as membership).
///
/// # Panics
///
/// Panics if empty returns `Some`, any member maps to the wrong value, any
/// non-member returns a value outside the stored value set, or inherent/UFCS
/// dispatch diverge.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_static_fn_contract<K, V, SF, Build, EvalI, EvalT, EvalOpt>(
    scope: &ContractScope,
    entries: &[(K, V)],
    nonmembers: &[K],
    mut build: Build,
    mut eval_inherent: EvalI,
    mut eval_ufcs: EvalT,
    mut eval_if_nonempty: EvalOpt,
) where
    K: Ord + Debug,
    V: Ord + Debug,
    Build: FnMut(&[(K, V)]) -> SF,
    EvalI: FnMut(&SF, &K) -> V,
    EvalT: FnMut(&SF, &K) -> V,
    EvalOpt: FnMut(&SF, &K) -> Option<V>,
{
    // 1. Empty static function returns None on every probe.
    {
        let empty = build(&[]);
        let ctx = scope.label(0, "static_fn", "empty");
        for probe in nonmembers
            .iter()
            .chain(entries.iter().map(|(k, _)| k))
            .take(16)
        {
            assert_eq!(
                eval_if_nonempty(&empty, probe),
                None,
                "{ctx}: empty static function must return None for {probe:?}"
            );
        }
    }

    if entries.is_empty() {
        return;
    }

    // 2. Non-empty static function: exact on members, stored-value-set on nonmembers.
    let model: BTreeMap<&K, &V> = entries.iter().map(|(k, v)| (k, v)).collect();
    let stored_values: BTreeSet<&V> = model.values().copied().collect();
    let ctx = scope.label(model.len(), "static_fn", "populated");
    let sf = build(entries);

    for (k, expected_v) in &model {
        let vi = eval_inherent(&sf, k);
        let vt = eval_ufcs(&sf, k);
        assert_inherent_trait_parity(&ctx, "eval", &vi, &vt);
        assert_eq!(
            &vi, *expected_v,
            "{ctx}: member {k:?} mapped to wrong value"
        );
        let vopt = eval_if_nonempty(&sf, k);
        assert_eq!(
            vopt.as_ref(),
            Some(*expected_v),
            "{ctx}: eval_if_nonempty disagrees on member {k:?}"
        );
    }

    for probe in nonmembers {
        if model.contains_key(probe) {
            continue;
        }
        let vi = eval_inherent(&sf, probe);
        let vt = eval_ufcs(&sf, probe);
        assert_inherent_trait_parity(&ctx, "eval_nonmember", &vi, &vt);
        assert!(
            stored_values.contains(&vi),
            "{ctx}: nonmember {probe:?} returned {vi:?}, which is not in the stored value set"
        );
        let vopt = eval_if_nonempty(&sf, probe);
        assert_eq!(
            vopt.as_ref(),
            Some(&vi),
            "{ctx}: eval_if_nonempty disagrees with eval on nonmember {probe:?}"
        );
    }
}

/// Standard bitset universe lengths covering word (64-bit) and superblock
/// (512-bit) boundaries.
pub const RANK_SELECT_BOUNDARY_LENS: [usize; 8] = [0, 1, 63, 64, 65, 511, 512, 513];

/// Verify succinct rank/select bitset contracts against a direct `Vec<bool>`
/// oracle across word and superblock boundaries.
///
/// # Panics
///
/// Panics if `universe_len`, `ones_count`, `rank1`, `rank0`, `select1`, or
/// `select0` disagrees with the `Vec<bool>` oracle at any tested boundary or
/// out-of-range ordinal.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_rank_select_contract<BS, Build, ULen, Ones, R1, R0, S1, S0>(
    scope: &ContractScope,
    fixtures: &[(&str, Vec<bool>)],
    mut build: Build,
    mut universe_len: ULen,
    mut ones_count: Ones,
    mut rank1: R1,
    mut rank0: R0,
    mut select1: S1,
    mut select0: S0,
) where
    Build: FnMut(&[bool]) -> BS,
    ULen: FnMut(&BS) -> usize,
    Ones: FnMut(&BS) -> usize,
    R1: FnMut(&BS, usize) -> usize,
    R0: FnMut(&BS, usize) -> usize,
    S1: FnMut(&BS, usize) -> Option<usize>,
    S0: FnMut(&BS, usize) -> Option<usize>,
{
    for (name, bits) in fixtures {
        let u = bits.len();
        let ctx = scope.label(u, "rank_select", name);
        let bs = build(bits);

        let one_positions: Vec<usize> = bits
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| b.then_some(i))
            .collect();
        let zero_positions: Vec<usize> = bits
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| (!b).then_some(i))
            .collect();

        assert_eq!(universe_len(&bs), u, "{ctx}: universe_len mismatch");
        assert_eq!(
            ones_count(&bs),
            one_positions.len(),
            "{ctx}: ones_count mismatch"
        );

        // Exclusive prefix popcount `rank1(pos)` / `rank0(pos)` for `0..=u`.
        let mut prefix_ones = 0usize;
        for (pos, &bit) in bits.iter().enumerate() {
            assert_eq!(rank1(&bs, pos), prefix_ones, "{ctx}: rank1({pos}) mismatch");
            assert_eq!(
                rank0(&bs, pos),
                pos - prefix_ones,
                "{ctx}: rank0({pos}) mismatch"
            );
            if bit {
                prefix_ones += 1;
            }
        }
        assert_eq!(rank1(&bs, u), prefix_ones, "{ctx}: rank1({u}) mismatch");
        assert_eq!(rank0(&bs, u), u - prefix_ones, "{ctx}: rank0({u}) mismatch");

        for (k, &expected_idx) in one_positions.iter().enumerate() {
            assert_eq!(
                select1(&bs, k),
                Some(expected_idx),
                "{ctx}: select1({k}) mismatch"
            );
        }
        assert_eq!(
            select1(&bs, one_positions.len()),
            None,
            "{ctx}: select1(ones_count) must return None"
        );

        for (k, &expected_idx) in zero_positions.iter().enumerate() {
            assert_eq!(
                select0(&bs, k),
                Some(expected_idx),
                "{ctx}: select0({k}) mismatch"
            );
        }
        assert_eq!(
            select0(&bs, zero_positions.len()),
            None,
            "{ctx}: select0(zeros_count) must return None"
        );
    }
}

/// Verify longest-prefix-match (`LPM`) routing contracts against an independent
/// linear maximum-prefix-length scan oracle.
///
/// Verifies both `longest_match(addr)` and exact rule lookup `get_exact(prefix)`
/// separately, including inherent vs UFCS parity, `/0` default routes, host
/// routes, overlapping hierarchies, duplicate prefixes (last-value-wins), and
/// misses.
///
/// # Panics
///
/// Panics if either longest-match or exact-rule lookup disagrees with the linear
/// mask-scan oracle.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_lpm_contract<P, Addr, V, Tbl, Build, Matches, PrefixLen, LpmI, LpmT, Exact>(
    scope: &ContractScope,
    step: &str,
    rules: &[(P, V)],
    probe_addrs: &[Addr],
    exact_probes: &[P],
    mut build: Build,
    mut prefix_matches: Matches,
    mut prefix_len: PrefixLen,
    mut longest_inherent: LpmI,
    mut longest_ufcs: LpmT,
    mut get_exact: Exact,
) where
    P: Ord + Clone + Debug,
    Addr: Debug,
    V: PartialEq + Clone + Debug,
    Build: FnMut(&[(P, V)]) -> Tbl,
    Matches: FnMut(&P, &Addr) -> bool,
    PrefixLen: FnMut(&P) -> u8,
    LpmI: FnMut(&Tbl, &Addr) -> Option<(P, V)>,
    LpmT: FnMut(&Tbl, &Addr) -> Option<(P, V)>,
    Exact: FnMut(&Tbl, &P) -> Option<V>,
{
    let ctx = scope.label(rules.len(), "lpm", step);
    let table = build(rules);

    // Last-value-wins deduplicated exact rule map.
    let mut exact_oracle: BTreeMap<P, V> = BTreeMap::new();
    for (p, v) in rules {
        exact_oracle.insert(p.clone(), v.clone());
    }

    for p in exact_probes {
        assert_eq!(
            get_exact(&table, p),
            exact_oracle.get(p).cloned(),
            "{ctx}: exact rule lookup mismatch for {p:?}"
        );
    }

    for addr in probe_addrs {
        let mut best: Option<(u8, P, V)> = None;
        for (p, v) in &exact_oracle {
            if prefix_matches(p, addr) {
                let plen = prefix_len(p);
                if best.as_ref().is_none_or(|(b_len, _, _)| plen > *b_len) {
                    best = Some((plen, p.clone(), v.clone()));
                }
            }
        }
        let expected = best.map(|(_, p, v)| (p, v));
        let got_i = longest_inherent(&table, addr);
        let got_t = longest_ufcs(&table, addr);
        assert_inherent_trait_parity(&ctx, "longest_match", &got_i, &got_t);
        assert_eq!(
            got_i, expected,
            "{ctx}: longest_match mismatch for address {addr:?}"
        );
    }
}

/// Verify disjoint interval set/map contracts against a finite discrete
/// point-level oracle over `domain_points`.
///
/// Checks pointwise membership/value at every point in `domain_points` AND
/// compares segment count independently from covered point cardinality.
///
/// # Panics
///
/// Panics if pointwise observation or canonical segment count disagrees with the
/// finite discrete oracle.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_interval_contract<Pt, Val, Col, Obs, SegCount>(
    scope: &ContractScope,
    step: &str,
    collection: &Col,
    domain_points: &[Pt],
    expected_segments: usize,
    mut observe_point: Obs,
    mut oracle_point: impl FnMut(&Pt) -> Val,
    mut segment_count: SegCount,
) where
    Pt: Debug,
    Val: PartialEq + Debug,
    Obs: FnMut(&Col, &Pt) -> Val,
    SegCount: FnMut(&Col) -> usize,
{
    let ctx = scope.label(domain_points.len(), "interval", step);
    assert_eq!(
        segment_count(collection),
        expected_segments,
        "{ctx}: canonical segment count mismatch"
    );
    for pt in domain_points {
        let actual = observe_point(collection, pt);
        let expected = oracle_point(pt);
        assert_eq!(actual, expected, "{ctx}: pointwise mismatch at {pt:?}");
    }
}

/// Verify compressed byte/UTF-8 prefix trie contracts against an independent
/// sorted `BTreeMap<Vec<u8>, V>` scan oracle.
///
/// Checks exact lookup, `longest_prefix`, `common_prefixes`, lexicographic
/// `keys_with_prefix`, and `prefix_count` across empty, NUL, `0xFF`, shared,
/// proper-prefix, and absent-neighbor probes.
///
/// # Panics
///
/// Panics if any exact, prefix, ancestor, or count query disagrees with the
/// sorted byte-slice scan oracle.
#[allow(clippy::too_many_arguments)]
#[track_caller]
pub fn run_prefix_contract<V, Trie, Build, Get, Longest, Common, WithPrefix, PrefixCount>(
    scope: &ContractScope,
    step: &str,
    entries: &[(Vec<u8>, V)],
    exact_probes: &[Vec<u8>],
    prefix_probes: &[Vec<u8>],
    ancestor_probes: &[Vec<u8>],
    mut build: Build,
    mut get: Get,
    mut longest_prefix: Longest,
    mut common_prefixes: Common,
    mut keys_with_prefix: WithPrefix,
    mut prefix_count: PrefixCount,
) where
    V: PartialEq + Clone + Debug,
    Build: FnMut(&[(Vec<u8>, V)]) -> Trie,
    Get: FnMut(&Trie, &[u8]) -> Option<V>,
    Longest: FnMut(&Trie, &[u8]) -> Option<(Vec<u8>, V)>,
    Common: FnMut(&Trie, &[u8]) -> Vec<(Vec<u8>, V)>,
    WithPrefix: FnMut(&Trie, &[u8]) -> Vec<Vec<u8>>,
    PrefixCount: FnMut(&Trie, &[u8]) -> usize,
{
    let ctx = scope.label(entries.len(), "prefix", step);
    let trie = build(entries);
    let mut model: BTreeMap<Vec<u8>, V> = BTreeMap::new();
    for (k, v) in entries {
        model.insert(k.clone(), v.clone());
    }

    for q in exact_probes {
        assert_eq!(
            get(&trie, q),
            model.get(q).cloned(),
            "{ctx}: exact lookup mismatch for {q:?}"
        );
    }

    for prefix in prefix_probes {
        let expected_keys: Vec<Vec<u8>> = model
            .keys()
            .filter(|k| k.starts_with(prefix.as_slice()))
            .cloned()
            .collect();
        let got_keys = keys_with_prefix(&trie, prefix);
        assert_eq!(
            got_keys, expected_keys,
            "{ctx}: keys_with_prefix mismatch for {prefix:?}"
        );
        assert_eq!(
            prefix_count(&trie, prefix),
            expected_keys.len(),
            "{ctx}: prefix_count mismatch for {prefix:?}"
        );
    }

    for q in ancestor_probes {
        let expected_common: Vec<(Vec<u8>, V)> = model
            .iter()
            .filter(|(k, _)| q.starts_with(k.as_slice()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let expected_longest = expected_common.last().cloned();
        assert_eq!(
            common_prefixes(&trie, q),
            expected_common,
            "{ctx}: common_prefixes mismatch for {q:?}"
        );
        assert_eq!(
            longest_prefix(&trie, q),
            expected_longest,
            "{ctx}: longest_prefix mismatch for {q:?}"
        );
    }
}

/// Expression-position contract macro verifying general query relations (`X`).
#[macro_export]
macro_rules! assert_frost_queries {
    (
        scope: $scope:expr,
        step: $step:expr,
        fixtures: $fixtures:expr,
        build: $build:expr,
        queries: $queries:expr,
        query: $query:expr,
        trait_query: $trait_query:expr,
        model: $model:expr,
        relation: $rel:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_queries_contract(
            &__scope,
            $step,
            $fixtures,
            $build,
            $queries,
            $query,
            $trait_query,
            $model,
            $rel,
        );
    }};
}

/// Expression-position contract macro verifying approximate membership (`MayContain`)
/// laws (`[FILTER-NO-FN]`, empty negativity, exact cardinality, optional FPR bounds).
#[macro_export]
macro_rules! assert_amq {
    (
        scope: $scope:expr,
        members: $members:expr,
        absent: $absent:expr,
        fpr_envelope: $env:expr,
        build: $build:expr,
        exact_len: $len_i:expr,
        trait_exact_len: $len_t:expr,
        may_contain: $probe_i:expr,
        trait_may_contain: $probe_t:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_amq_contract(
            &__scope, $members, $absent, $env, $build, $len_i, $len_t, $probe_i, $probe_t,
        );
    }};
}

/// Expression-position contract macro verifying checked `Prefiltered` exact reads
/// and lossless rejection of incomplete filters.
#[macro_export]
macro_rules! assert_prefiltered {
    (
        scope: $scope:expr,
        members: $members:expr,
        absent: $absent:expr,
        build_always_positive: $build_pos:expr,
        build_real: $build_real:expr,
        lookup: $lookup_i:expr,
        trait_lookup: $lookup_t:expr,
        make_incomplete_pair: $mk_bad:expr,
        try_from_incomplete: $try_bad:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_prefiltered_contract(
            &__scope,
            $members,
            $absent,
            $build_pos,
            $build_real,
            $lookup_i,
            $lookup_t,
            $mk_bad,
            $try_bad,
        );
    }};
}

/// Expression-position contract macro verifying keyless `StaticFunction` laws
/// (`[STATIC-FUNC-DOMAIN]`).
#[macro_export]
macro_rules! assert_static_fn {
    (
        scope: $scope:expr,
        entries: $entries:expr,
        nonmembers: $nonmembers:expr,
        build: $build:expr,
        eval: $eval_i:expr,
        trait_eval: $eval_t:expr,
        eval_if_nonempty: $eval_opt:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_static_fn_contract(
            &__scope,
            $entries,
            $nonmembers,
            $build,
            $eval_i,
            $eval_t,
            $eval_opt,
        );
    }};
}

/// Expression-position contract macro verifying succinct rank/select bitsets
/// against a `Vec<bool>` oracle.
#[macro_export]
macro_rules! assert_rank_select {
    (
        scope: $scope:expr,
        fixtures: $fixtures:expr,
        build: $build:expr,
        universe_len: $ulen:expr,
        ones_count: $ones:expr,
        rank1: $r1:expr,
        rank0: $r0:expr,
        select1: $s1:expr,
        select0: $s0:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_rank_select_contract(
            &__scope, $fixtures, $build, $ulen, $ones, $r1, $r0, $s1, $s0,
        );
    }};
}

/// Expression-position contract macro verifying longest-prefix-match (`LPM`)
/// routing against an independent linear mask-scan oracle.
#[macro_export]
macro_rules! assert_lpm {
    (
        scope: $scope:expr,
        step: $step:expr,
        rules: $rules:expr,
        probe_addrs: $addrs:expr,
        exact_probes: $exact:expr,
        build: $build:expr,
        prefix_matches: $matches:expr,
        prefix_len: $plen:expr,
        longest_match: $lpm_i:expr,
        trait_longest_match: $lpm_t:expr,
        get_exact: $get_exact:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_lpm_contract(
            &__scope, $step, $rules, $addrs, $exact, $build, $matches, $plen, $lpm_i, $lpm_t,
            $get_exact,
        );
    }};
}

/// Expression-position contract macro verifying disjoint interval set/map
/// pointwise semantics and canonical segment counts.
#[macro_export]
macro_rules! assert_interval {
    (
        scope: $scope:expr,
        step: $step:expr,
        collection: $coll:expr,
        domain_points: $pts:expr,
        expected_segments: $segs:expr,
        observe_point: $obs:expr,
        oracle_point: $oracle:expr,
        segment_count: $seg_fn:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_interval_contract(
            &__scope, $step, $coll, $pts, $segs, $obs, $oracle, $seg_fn,
        );
    }};
}

/// Expression-position contract macro verifying compressed prefix trie exact,
/// longest-prefix, common-prefix, descendant, and count queries.
#[macro_export]
macro_rules! assert_prefix {
    (
        scope: $scope:expr,
        step: $step:expr,
        entries: $entries:expr,
        exact_probes: $exact:expr,
        prefix_probes: $prefixes:expr,
        ancestor_probes: $ancestors:expr,
        build: $build:expr,
        get: $get:expr,
        longest_prefix: $longest:expr,
        common_prefixes: $common:expr,
        keys_with_prefix: $with_prefix:expr,
        prefix_count: $count:expr $(,)?
    ) => {{
        let __scope = $scope;
        $crate::contracts::exotic::run_prefix_contract(
            &__scope,
            $step,
            $entries,
            $exact,
            $prefixes,
            $ancestors,
            $build,
            $get,
            $longest,
            $common,
            $with_prefix,
            $count,
        );
    }};
}
