//! Finite formal models for Phase E5 CIDR / `BitPrefix` LPM laws:
//! - `[LPM-CANON]`: canonical `BitPrefix` validation (`prefix_len <= MAX_PREFIX_LEN`
//!   and zero host bits in `new()`; explicit idempotent masking in `new_masked()`).
//! - `[LPM-SPECIFICITY]`: coexisting overlapping `/0..=/W` hierarchies
//!   (`longest_match`, strictly descending `all_matches`, `exact_match`,
//!   `subnets`, `supernets` including unstored query prefixes).
//! - `[LPM-INTERVAL-PARITY]`: `compile_to_interval_map()` and
//!   `compile_to_interval_set()` match longest-prefix lookup and an independent
//!   linear max-prefix oracle with maximal equal-value coalescing.

use std::collections::BTreeMap;

use frost_core::read::SetContains;
use frost_test_support::exotic_workloads::{
    bitnet4_exhaustive_corpus, mask_bitnet4, mask_ipv4, mask_ipv6, oracle_lpm_bitnet4,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrefixError {
    InvalidPrefixLen,
    NonZeroHostBits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct BitPrefixModel<W> {
    network: W,
    prefix_len: u8,
}

// ===========================================================================
// 1. [LPM-CANON]
// ===========================================================================

#[derive(Clone, Copy)]
struct CanonBehavior {
    reject_nonzero_host_bits: bool,
    allow_full_max_len: bool,
    zero_all_bits_on_zero_len: bool,
}

const REFERENCE_CANON: CanonBehavior = CanonBehavior {
    reject_nonzero_host_bits: true,
    allow_full_max_len: true,
    zero_all_bits_on_zero_len: true,
};

fn apply_mask_u128(addr: u128, max_len: u8, plen: u8, behavior: CanonBehavior) -> u128 {
    let domain_mask = if max_len == 128 {
        u128::MAX
    } else {
        (1_u128 << max_len) - 1
    };
    let clean = addr & domain_mask;
    if plen == 0 {
        return if behavior.zero_all_bits_on_zero_len {
            0
        } else {
            clean
        };
    }
    if plen >= max_len {
        return clean;
    }
    let keep = domain_mask & (!0_u128 << (max_len - plen));
    clean & keep
}

fn new_prefix_checked(
    addr: u128,
    max_len: u8,
    plen: u8,
    behavior: CanonBehavior,
) -> Result<BitPrefixModel<u128>, PrefixError> {
    let valid_len = if behavior.allow_full_max_len {
        plen <= max_len
    } else {
        plen < max_len
    };
    if !valid_len {
        return Err(PrefixError::InvalidPrefixLen);
    }
    let masked = apply_mask_u128(addr, max_len, plen, behavior);
    if behavior.reject_nonzero_host_bits && masked != addr {
        return Err(PrefixError::NonZeroHostBits);
    }
    Ok(BitPrefixModel {
        network: if behavior.reject_nonzero_host_bits {
            masked
        } else {
            addr
        },
        prefix_len: plen,
    })
}

fn new_prefix_masked(
    addr: u128,
    max_len: u8,
    plen: u8,
    behavior: CanonBehavior,
) -> Result<BitPrefixModel<u128>, PrefixError> {
    let valid_len = if behavior.allow_full_max_len {
        plen <= max_len
    } else {
        plen < max_len
    };
    if !valid_len {
        return Err(PrefixError::InvalidPrefixLen);
    }
    Ok(BitPrefixModel {
        network: apply_mask_u128(addr, max_len, plen, behavior),
        prefix_len: plen,
    })
}

fn lpm_canon_law(behavior: CanonBehavior) -> bool {
    // 1. Exhaustive 4-bit `BitNet4` (`addr in 0..16`, `plen in 0..=8`).
    for addr in 0_u8..16 {
        for plen in 0_u8..=8 {
            let checked = new_prefix_checked(u128::from(addr), 4, plen, behavior);
            let masked = new_prefix_masked(u128::from(addr), 4, plen, behavior);
            if plen > 4 {
                if checked != Err(PrefixError::InvalidPrefixLen)
                    || masked != Err(PrefixError::InvalidPrefixLen)
                {
                    return false;
                }
                continue;
            }
            let expected_net = u128::from(mask_bitnet4(addr, plen));
            let Ok(m_pref) = masked else {
                return false;
            };
            if m_pref.network != expected_net || m_pref.prefix_len != plen {
                return false;
            }
            // Idempotence & canonical round-trip:
            if new_prefix_masked(m_pref.network, 4, plen, behavior) != Ok(m_pref)
                || new_prefix_checked(m_pref.network, 4, plen, behavior) != Ok(m_pref)
            {
                return false;
            }
            let expected_checked = if u128::from(addr) == expected_net {
                Ok(m_pref)
            } else {
                Err(PrefixError::NonZeroHostBits)
            };
            if checked != expected_checked {
                return false;
            }
        }
    }

    // 2. IPv4 (`MAX = 32`) & IPv6 (`MAX = 128`, including `/63`, `/64`, `/65` word seams).
    for &addr4 in &[0_u32, 1, 0x0A00_0001, 0xC0A8_0100, u32::MAX] {
        for plen in [0_u8, 1, 8, 24, 31, 32, 33, 255] {
            let res = new_prefix_checked(u128::from(addr4), 32, plen, behavior);
            if plen > 32 {
                if res != Err(PrefixError::InvalidPrefixLen) {
                    return false;
                }
            } else {
                let canon = u128::from(mask_ipv4(addr4, plen));
                let ok = u128::from(addr4) == canon;
                if res.is_ok() != ok {
                    return false;
                }
            }
        }
    }
    for &addr6 in &[
        0_u128,
        1_u128,
        1_u128 << 63,
        1_u128 << 64,
        0x2001_0db8_0000_0001_0000_0000_0000_0000_u128,
        u128::MAX,
    ] {
        for plen in [0_u8, 1, 32, 63, 64, 65, 127, 128, 129, 255] {
            let res = new_prefix_checked(addr6, 128, plen, behavior);
            if plen > 128 {
                if res != Err(PrefixError::InvalidPrefixLen) {
                    return false;
                }
            } else {
                let canon = mask_ipv6(addr6, plen);
                if res.is_ok() != (addr6 == canon) {
                    return false;
                }
            }
        }
    }
    true
}

#[test]
fn bit_prefix_constructors_enforce_length_bounds_and_zero_host_bits() {
    assert!(lpm_canon_law(REFERENCE_CANON));

    // Mutant 1: accepting non-zero host bits in `new()`.
    assert!(!lpm_canon_law(CanonBehavior {
        reject_nonzero_host_bits: false,
        ..REFERENCE_CANON
    }));
    // Mutant 2: off-by-one `plen < MAX_PREFIX_LEN` rejecting `/4`, `/32`, `/128` host routes.
    assert!(!lpm_canon_law(CanonBehavior {
        allow_full_max_len: false,
        ..REFERENCE_CANON
    }));
    // Mutant 3: broken `/0` shift leaving address bits unmasked on `/0`.
    assert!(!lpm_canon_law(CanonBehavior {
        zero_all_bits_on_zero_len: false,
        ..REFERENCE_CANON
    }));
}

// ===========================================================================
// 2. [LPM-SPECIFICITY]
// ===========================================================================

type P4 = BitPrefixModel<u8>;

impl P4 {
    fn masked(addr: u8, plen: u8) -> Self {
        Self {
            network: mask_bitnet4(addr, plen),
            prefix_len: plen,
        }
    }

    fn covers_addr(self, addr: u8) -> bool {
        mask_bitnet4(addr, self.prefix_len) == self.network
    }

    fn covers_prefix(self, other: Self) -> bool {
        self.prefix_len <= other.prefix_len
            && mask_bitnet4(other.network, self.prefix_len) == self.network
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpecificityBehavior {
    Reference,
    PickShortest,
    AscendingAllMatches,
    DeleteShadowedSupernets,
    RequireStoredRelativeQuery,
}

impl SpecificityBehavior {
    const fn pick_longest(self) -> bool {
        !matches!(self, Self::PickShortest)
    }

    const fn descending_all_matches(self) -> bool {
        !matches!(self, Self::AscendingAllMatches)
    }

    const fn retain_shadowed_rules(self) -> bool {
        !matches!(self, Self::DeleteShadowedSupernets)
    }

    const fn allow_unstored_relative_query(self) -> bool {
        !matches!(self, Self::RequireStoredRelativeQuery)
    }
}

const REFERENCE_SPECIFICITY: SpecificityBehavior = SpecificityBehavior::Reference;

struct LpmMap4Model<V> {
    /// Stored canonical rules `(prefix_len, network) -> value` (`[SET-REP]` last-value-wins).
    entries: BTreeMap<(u8, u8), V>,
    behavior: SpecificityBehavior,
}

impl<V: Copy + Eq> LpmMap4Model<V> {
    fn from_rules(rules: &[((u8, u8), V)], behavior: SpecificityBehavior) -> Self {
        let mut entries = BTreeMap::new();
        for &((net, plen), val) in rules {
            let p = P4::masked(net, plen);
            if !behavior.retain_shadowed_rules() {
                // Wrong definition: drops any existing less-specific ancestor when inserting a child!
                entries.retain(|&(old_len, old_net), _| {
                    let old_p = P4::masked(old_net, old_len);
                    !old_p.covers_prefix(p) || old_p == p
                });
            }
            entries.insert((p.prefix_len, p.network), val);
        }
        Self { entries, behavior }
    }

    fn exact_match(&self, p: P4) -> Option<&V> {
        self.entries.get(&(p.prefix_len, p.network))
    }

    fn all_matches(&self, addr: u8) -> Vec<(P4, V)> {
        let mut out: Vec<(P4, V)> = self
            .entries
            .iter()
            .filter_map(|(&(plen, net), &val)| {
                let p = P4 {
                    network: net,
                    prefix_len: plen,
                };
                p.covers_addr(addr).then_some((p, val))
            })
            .collect();
        if self.behavior.descending_all_matches() {
            out.sort_by_key(|(p, _)| core::cmp::Reverse(p.prefix_len));
        } else {
            out.sort_by_key(|(p, _)| p.prefix_len);
        }
        out
    }

    fn longest_match(&self, addr: u8) -> Option<(P4, V)> {
        let matches = self.all_matches(addr);
        if self.behavior.pick_longest() {
            matches.into_iter().max_by_key(|(p, _)| p.prefix_len)
        } else {
            matches.into_iter().min_by_key(|(p, _)| p.prefix_len)
        }
    }

    fn contains_addr(&self, addr: u8) -> bool {
        self.longest_match(addr).is_some()
    }

    fn subnets(&self, query: P4) -> Vec<(P4, V)> {
        if !self.behavior.allow_unstored_relative_query() && self.exact_match(query).is_none() {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter_map(|(&(plen, net), &val)| {
                let p = P4 {
                    network: net,
                    prefix_len: plen,
                };
                query.covers_prefix(p).then_some((p, val))
            })
            .collect()
    }

    fn supernets(&self, query: P4) -> Vec<(P4, V)> {
        if !self.behavior.allow_unstored_relative_query() && self.exact_match(query).is_none() {
            return Vec::new();
        }
        let mut out: Vec<(P4, V)> = self
            .entries
            .iter()
            .filter_map(|(&(plen, net), &val)| {
                let p = P4 {
                    network: net,
                    prefix_len: plen,
                };
                p.covers_prefix(query).then_some((p, val))
            })
            .collect();
        out.sort_by_key(|(p, _)| core::cmp::Reverse(p.prefix_len));
        out
    }
}

impl<V> SetContains<P4> for LpmMap4Model<V> {
    fn contains(&self, query: &P4) -> bool {
        self.entries
            .contains_key(&(query.prefix_len, query.network))
    }
}

fn lpm_specificity_law(behavior: SpecificityBehavior) -> bool {
    let corpus = bitnet4_exhaustive_corpus();
    let all_prefixes: Vec<P4> = corpus
        .all_canonical_prefixes
        .iter()
        .map(|&(net, plen)| P4::masked(net, plen))
        .collect();

    for table in &corpus.sample_tables {
        let model = LpmMap4Model::from_rules(table, behavior);
        // Independent deduplicated reference table (`[SET-REP]` last-value-wins).
        let mut expected_exact: BTreeMap<P4, u16> = BTreeMap::new();
        for &((net, plen), val) in table {
            expected_exact.insert(P4::masked(net, plen), val);
        }

        for &p in &all_prefixes {
            if model.contains(&p) != expected_exact.contains_key(&p)
                || model.exact_match(p).copied() != expected_exact.get(&p).copied()
            {
                return false;
            }
            let expected_subnets: Vec<(P4, u16)> = expected_exact
                .iter()
                .filter(|&(cand, _)| p.covers_prefix(*cand))
                .map(|(&cand, &v)| (cand, v))
                .collect();
            let mut actual_sub = model.subnets(p);
            actual_sub.sort_by_key(|(cand, _)| *cand);
            if actual_sub != expected_subnets {
                return false;
            }

            let mut expected_supernets: Vec<(P4, u16)> = expected_exact
                .iter()
                .filter(|&(cand, _)| cand.covers_prefix(p))
                .map(|(&cand, &v)| (cand, v))
                .collect();
            expected_supernets.sort_by_key(|(cand, _)| core::cmp::Reverse(cand.prefix_len));
            if model.supernets(p) != expected_supernets {
                return false;
            }
        }

        for addr in 0_u8..16 {
            let expected_best =
                oracle_lpm_bitnet4(table, addr).map(|((n, l), v)| (P4::masked(n, l), v));
            let actual_best = model.longest_match(addr);
            if actual_best != expected_best || model.contains_addr(addr) != expected_best.is_some()
            {
                return false;
            }
            let matches = model.all_matches(addr);
            if matches.first().copied() != expected_best
                || !matches
                    .windows(2)
                    .all(|w| w[0].0.prefix_len > w[1].0.prefix_len)
            {
                return false;
            }
            let exp_count = expected_exact
                .keys()
                .filter(|cand| cand.covers_addr(addr))
                .count();
            if matches.len() != exp_count {
                return false;
            }
        }
    }
    true
}

#[test]
fn overlapping_prefix_hierarchies_preserve_specificity_and_relatives() {
    assert!(lpm_specificity_law(REFERENCE_SPECIFICITY));

    // Mutant 1: returning shortest match instead of longest match.
    assert!(!lpm_specificity_law(SpecificityBehavior::PickShortest));
    // Mutant 2: returning `all_matches` ascending instead of strictly descending in `prefix_len`.
    assert!(!lpm_specificity_law(
        SpecificityBehavior::AscendingAllMatches
    ));
    // Mutant 3: deleting shadowed supernets on child insert instead of retaining coexisting hierarchies.
    assert!(!lpm_specificity_law(
        SpecificityBehavior::DeleteShadowedSupernets
    ));
    // Mutant 4: failing `subnets`/`supernets` when the query prefix itself is not stored.
    assert!(!lpm_specificity_law(
        SpecificityBehavior::RequireStoredRelativeQuery
    ));
}

// ===========================================================================
// 3. [LPM-INTERVAL-PARITY]
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClosedRange4 {
    lo: u8,
    hi: u8,
}

impl ClosedRange4 {
    fn contains(self, addr: u8) -> bool {
        self.lo <= addr && addr <= self.hi
    }
}

#[derive(Clone, Copy)]
struct CompileBehavior {
    emit_right_remainder: bool,
    inner_wins_precedence: bool,
    coalesce_equal_adjacent: bool,
}

const REFERENCE_COMPILE: CompileBehavior = CompileBehavior {
    emit_right_remainder: true,
    inner_wins_precedence: true,
    coalesce_equal_adjacent: true,
};

fn prefix_range4(p: P4) -> ClosedRange4 {
    let width: u8 = if p.prefix_len == 0 {
        16
    } else {
        1_u8 << (4 - p.prefix_len)
    };
    ClosedRange4 {
        lo: p.network,
        hi: p.network + width - 1,
    }
}

/// Flatten an LPM hierarchy into sorted disjoint intervals using an explicit
/// ancestor stack (modeling single-pass DFS preorder interval compilation).
fn compile_to_interval_map4<V: Copy + Eq>(
    lpm: &LpmMap4Model<V>,
    behavior: CompileBehavior,
) -> Vec<(ClosedRange4, V)> {
    // Sort stored entries in DFS preorder: ascending `network`, then ascending `prefix_len`
    // (parents visit strictly before their sub-prefixes!).
    let mut preorder: Vec<(ClosedRange4, V)> = lpm
        .entries
        .iter()
        .map(|(&(plen, net), &val)| {
            (
                prefix_range4(P4 {
                    network: net,
                    prefix_len: plen,
                }),
                val,
            )
        })
        .collect();
    preorder.sort_by_key(|(r, _)| (r.lo, core::cmp::Reverse(r.hi)));

    let mut stack: Vec<(u8, u8, V)> = Vec::new(); // (cursor_lo, hi, val)
    let mut raw: Vec<(ClosedRange4, V)> = Vec::new();

    let push_piece = |out: &mut Vec<(ClosedRange4, V)>, lo: u8, hi: u8, val: V| {
        if lo > hi {
            return;
        }
        if behavior.coalesce_equal_adjacent
            && let Some((last_r, last_v)) = out.last_mut()
            && *last_v == val
            && last_r.hi + 1 == lo
        {
            last_r.hi = hi;
            return;
        }
        out.push((ClosedRange4 { lo, hi }, val));
    };

    for (child_r, child_v) in preorder {
        while let Some(&(cur_lo, top_hi, top_v)) = stack.last() {
            if top_hi < child_r.lo {
                stack.pop();
                if behavior.emit_right_remainder {
                    push_piece(&mut raw, cur_lo, top_hi, top_v);
                }
            } else {
                break;
            }
        }
        if let Some((cur_lo, _, top_v)) = stack.last_mut() {
            if *cur_lo < child_r.lo {
                push_piece(&mut raw, *cur_lo, child_r.lo - 1, *top_v);
            }
            *cur_lo = child_r.hi.saturating_add(1);
            let effective_v = if behavior.inner_wins_precedence {
                child_v
            } else {
                *top_v
            };
            stack.push((child_r.lo, child_r.hi, effective_v));
        } else {
            stack.push((child_r.lo, child_r.hi, child_v));
        }
    }
    while let Some((cur_lo, top_hi, top_v)) = stack.pop() {
        if behavior.emit_right_remainder || stack.is_empty() && raw.is_empty() {
            push_piece(&mut raw, cur_lo, top_hi, top_v);
        }
    }
    raw
}

fn compile_to_interval_set4<V: Copy + Eq>(
    lpm: &LpmMap4Model<V>,
    behavior: CompileBehavior,
) -> Vec<ClosedRange4> {
    let unit_rules: Vec<((u8, u8), ())> = lpm
        .entries
        .keys()
        .map(|&(plen, net)| ((net, plen), ()))
        .collect();
    let unit_lpm = LpmMap4Model::from_rules(&unit_rules, REFERENCE_SPECIFICITY);
    compile_to_interval_map4(&unit_lpm, behavior)
        .into_iter()
        .map(|(r, ())| r)
        .collect()
}

fn interval_map_is_canonical<V: Eq>(runs: &[(ClosedRange4, V)], require_coalesced: bool) -> bool {
    runs.iter().all(|(r, _)| r.lo <= r.hi && r.hi < 16)
        && runs.windows(2).all(|w| {
            w[0].0.hi < w[1].0.lo
                && (!require_coalesced || w[0].0.hi + 1 < w[1].0.lo || w[0].1 != w[1].1)
        })
}

fn check_one_table_parity(rules: &[((u8, u8), u16)], behavior: CompileBehavior) -> bool {
    let lpm = LpmMap4Model::from_rules(rules, REFERENCE_SPECIFICITY);
    let compiled_map = compile_to_interval_map4(&lpm, behavior);
    let compiled_set = compile_to_interval_set4(&lpm, behavior);
    if !interval_map_is_canonical(&compiled_map, true)
        || !compiled_set
            .windows(2)
            .all(|w| w[0].hi + 1 < w[1].lo && w[0].lo <= w[0].hi)
    {
        return false;
    }
    for addr in 0_u8..16 {
        let map_val = compiled_map
            .iter()
            .find_map(|&(r, v)| r.contains(addr).then_some(v));
        let set_hit = compiled_set.iter().any(|r| r.contains(addr));
        let lpm_val = lpm.longest_match(addr).map(|(_, v)| v);
        let oracle_val = oracle_lpm_bitnet4(rules, addr).map(|(_, v)| v);
        if map_val != lpm_val
            || map_val != oracle_val
            || set_hit != lpm.contains_addr(addr)
            || set_hit != oracle_val.is_some()
        {
            return false;
        }
    }
    true
}

fn lpm_interval_parity_law(behavior: CompileBehavior) -> bool {
    let corpus = bitnet4_exhaustive_corpus();
    for table in &corpus.sample_tables {
        if !check_one_table_parity(table, behavior) {
            return false;
        }
    }

    // Exhaustive `3^5 = 243` ternary assignments (`None`, `Some(1)`, `Some(2)`) over
    // `{0/0, 8/1, 8/2, 12/2, 10/3}` pinning equal-value sibling/child coalescing!
    let shape: [(u8, u8); 5] = [(0, 0), (8, 1), (8, 2), (12, 2), (10, 3)];
    for code in 0_u32..243 {
        let mut c = code;
        let mut rules = Vec::new();
        for &prefix in &shape {
            match c % 3 {
                1 => rules.push((prefix, 1_u16)),
                2 => rules.push((prefix, 2_u16)),
                _ => {}
            }
            c /= 3;
        }
        if !check_one_table_parity(&rules, behavior) {
            return false;
        }
    }
    true
}

#[test]
fn compiled_disjoint_intervals_match_longest_prefix_oracle_exhaustively() {
    assert!(lpm_interval_parity_law(REFERENCE_COMPILE));

    // Mutant 1: dropping the trailing right remainder of a supernet after a child hole.
    assert!(!lpm_interval_parity_law(CompileBehavior {
        emit_right_remainder: false,
        ..REFERENCE_COMPILE
    }));
    // Mutant 2: outer supernet precedence instead of inner longest-prefix precedence on overlap.
    assert!(!lpm_interval_parity_law(CompileBehavior {
        inner_wins_precedence: false,
        ..REFERENCE_COMPILE
    }));
    // Mutant 3: skipping maximal equal-value coalescing of touching sibling intervals.
    assert!(!lpm_interval_parity_law(CompileBehavior {
        coalesce_equal_adjacent: false,
        ..REFERENCE_COMPILE
    }));
}
