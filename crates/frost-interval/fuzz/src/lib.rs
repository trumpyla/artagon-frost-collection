//! Differential fuzz oracles for Frost's disjoint interval algebra and
//! bounded-discrete integer-interval conversion bridge.
//!
//! The library target exposes bounded decoders and typed oracle entry points so
//! `make fuzz-check` replays seed corpora, synthetic byte sweeps, and direct
//! typed edge cases under the pinned stable Rust 1.99.1 compiler, while
//! `cargo-fuzz` / `libFuzzer` drives the binary targets under `fuzz_targets/`.

#![forbid(unsafe_code)]

pub mod lpm_patricia;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use arbitrary::{Arbitrary, Result as ArbitraryResult, Unstructured};
use frost::TryFreezeWith;
use frost::integer::{FrozenIntSet, IntSetPolicy};
use frost::interval::{
    FrozenIntervalMap, FrozenIntervalSet, IntBridgeError, IntBridgePolicy, Interval, IntervalMap,
    IntervalSet, RawIntervalMap,
};

/// Maximum number of intervals or integer keys decoded per operand.
pub const MAX_ITEMS: usize = 64;

/// Map payload whose `PartialEq`/`Eq` depends only on `bucket`, while `tag`
/// remains observable to verify left-representative retention across coalescing
/// and `RawIntervalMap::normalize`.
#[derive(Clone, Copy, Debug)]
pub struct RepVal {
    pub bucket: u8,
    pub tag: u16,
}

impl PartialEq for RepVal {
    fn eq(&self, other: &Self) -> bool {
        self.bucket == other.bucket
    }
}

impl Eq for RepVal {}

/// Move-only (`!Clone`, `!Copy`) payload verifying zero-clone disjoint map
/// coalescing and intact input recovery on overlap rejection.
#[derive(Debug)]
pub struct MoveRepVal(pub RepVal);

impl PartialEq for MoveRepVal {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for MoveRepVal {}

/// Encoded interval spec covering all nine `(Bound, Bound)` endpoint shapes.
#[derive(Clone, Copy, Debug)]
pub struct BoundIntervalSpec {
    pub shape: u8,
    pub lo: i8,
    pub hi: i8,
    pub bucket: u8,
    pub tag: u16,
}

impl BoundIntervalSpec {
    #[must_use]
    pub fn to_bounds(self) -> (Bound<i8>, Bound<i8>) {
        let lo_bound = match self.shape % 3 {
            0 => Bound::Included(self.lo),
            1 => Bound::Excluded(self.lo),
            _ => Bound::Unbounded,
        };
        let hi_bound = match (self.shape / 3) % 3 {
            0 => Bound::Included(self.hi),
            1 => Bound::Excluded(self.hi),
            _ => Bound::Unbounded,
        };
        (lo_bound, hi_bound)
    }

    #[must_use]
    pub fn to_interval(self) -> Interval<i8> {
        Interval::from_bounds(self.to_bounds())
    }

    #[must_use]
    pub const fn rep_val(self) -> RepVal {
        RepVal {
            bucket: self.bucket & 0x03,
            tag: self.tag,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisjointIntervalCase {
    pub left: Vec<BoundIntervalSpec>,
    pub right: Vec<BoundIntervalSpec>,
    pub point_edits: Vec<(bool, i8)>,
}

impl<'a> Arbitrary<'a> for DisjointIntervalCase {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbitraryResult<Self> {
        if u.is_empty() {
            return Ok(Self {
                left: Vec::new(),
                right: Vec::new(),
                point_edits: Vec::new(),
            });
        }
        let left_req = usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1);
        let right_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1)
        };
        let edit_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1)
        };

        let mut left = Vec::with_capacity(left_req.min(u.len() / 5));
        for (idx, _) in (0..left_req).enumerate() {
            if u.len() < 5 {
                break;
            }
            let shape = u.arbitrary::<u8>()?;
            let lo = i8::from_le_bytes([u.arbitrary::<u8>()?]);
            let hi = i8::from_le_bytes([u.arbitrary::<u8>()?]);
            let bucket = u.arbitrary::<u8>()?;
            let tag_lo = u.arbitrary::<u8>()?;
            left.push(BoundIntervalSpec {
                shape,
                lo,
                hi,
                bucket,
                tag: (u16::try_from(idx).unwrap_or(0) << 8) | u16::from(tag_lo),
            });
        }

        let mut right = Vec::with_capacity(right_req.min(u.len() / 5));
        for (idx, _) in (0..right_req).enumerate() {
            if u.len() < 5 {
                break;
            }
            let shape = u.arbitrary::<u8>()?;
            let lo = i8::from_le_bytes([u.arbitrary::<u8>()?]);
            let hi = i8::from_le_bytes([u.arbitrary::<u8>()?]);
            let bucket = u.arbitrary::<u8>()?;
            let tag_lo = u.arbitrary::<u8>()?;
            right.push(BoundIntervalSpec {
                shape,
                lo,
                hi,
                bucket,
                tag: 0x8000 | (u16::try_from(idx).unwrap_or(0) << 8) | u16::from(tag_lo),
            });
        }

        let mut point_edits = Vec::with_capacity(edit_req.min(u.len() / 2));
        for _ in 0..edit_req {
            if u.len() < 2 {
                break;
            }
            let insert = (u.arbitrary::<u8>()? & 1) == 0;
            let value = i8::from_le_bytes([u.arbitrary::<u8>()?]);
            point_edits.push((insert, value));
        }

        Ok(Self {
            left,
            right,
            point_edits,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PolicyMode {
    Auto,
    Sorted,
    Dense,
    Roaring,
    Chunked,
}

impl PolicyMode {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Sorted,
        Self::Dense,
        Self::Roaring,
        Self::Chunked,
    ];

    #[must_use]
    pub fn from_byte(byte: u8) -> Self {
        Self::ALL[usize::from(byte) % Self::ALL.len()]
    }

    #[must_use]
    pub const fn to_policy(self) -> IntSetPolicy {
        let base = match self {
            Self::Auto => IntSetPolicy::auto(),
            Self::Sorted => IntSetPolicy::sorted(),
            Self::Dense => IntSetPolicy::dense(),
            Self::Roaring => IntSetPolicy::roaring(),
            Self::Chunked => IntSetPolicy::chunked(),
        };
        base.with_dense_budget(16 * 1024 * 1024)
            .with_roaring_partition_limit(4096)
    }
}

#[derive(Clone, Debug)]
pub struct IntegerBridgeCase {
    pub source_mode: PolicyMode,
    pub target_mode: PolicyMode,
    pub cap_slack: u8,
    pub i16_values: Vec<i16>,
    pub char_offsets: Vec<u8>,
    pub high_u64_offsets: Vec<u8>,
}

impl<'a> Arbitrary<'a> for IntegerBridgeCase {
    fn arbitrary(u: &mut Unstructured<'a>) -> ArbitraryResult<Self> {
        if u.is_empty() {
            return Ok(Self {
                source_mode: PolicyMode::Auto,
                target_mode: PolicyMode::Auto,
                cap_slack: 0,
                i16_values: Vec::new(),
                char_offsets: Vec::new(),
                high_u64_offsets: Vec::new(),
            });
        }
        let source_mode = PolicyMode::from_byte(u.arbitrary::<u8>()?);
        let target_mode = if u.is_empty() {
            PolicyMode::Auto
        } else {
            PolicyMode::from_byte(u.arbitrary::<u8>()?)
        };
        let cap_slack = if u.is_empty() {
            0
        } else {
            u.arbitrary::<u8>()?
        };
        let i16_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % (MAX_ITEMS + 1)
        };
        let char_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % 33
        };
        let u64_req = if u.is_empty() {
            0
        } else {
            usize::from(u.arbitrary::<u8>()?) % 33
        };

        let mut i16_values = Vec::with_capacity(i16_req.min(u.len() / 2));
        for _ in 0..i16_req {
            if u.len() < 2 {
                break;
            }
            let lo = u.arbitrary::<u8>()?;
            let hi = u.arbitrary::<u8>()?;
            i16_values.push(i16::from_le_bytes([lo, hi]));
        }

        let mut char_offsets = Vec::with_capacity(char_req.min(u.len()));
        for _ in 0..char_req {
            if u.is_empty() {
                break;
            }
            char_offsets.push(u.arbitrary::<u8>()? % 32);
        }

        let mut high_u64_offsets = Vec::with_capacity(u64_req.min(u.len()));
        for _ in 0..u64_req {
            if u.is_empty() {
                break;
            }
            high_u64_offsets.push(u.arbitrary::<u8>()?);
        }

        Ok(Self {
            source_mode,
            target_mode,
            cap_slack,
            i16_values,
            char_offsets,
            high_u64_offsets,
        })
    }
}

fn assert_set_matches_oracle(set: &FrozenIntervalSet<i8>, oracle: &BTreeSet<i8>) {
    for pt in i8::MIN..=i8::MAX {
        assert_eq!(
            set.contains(&pt),
            oracle.contains(&pt),
            "membership mismatch at {pt}"
        );
    }
    assert_eq!(set.is_empty(), oracle.is_empty());
    assert_eq!(set.is_all(), oracle.len() == 256);
    assert_eq!(set.count(), oracle.len() as u128);
    assert_eq!(set.checked_count(), Some(oracle.len() as u128));

    let members: Vec<i8> = set.iter().collect();
    let expected_members: Vec<i8> = oracle.iter().copied().collect();
    assert_eq!(members, expected_members);

    // Verify canonical minimal maximal non-adjacent closed intervals.
    let closed = set.closed_intervals();
    assert_eq!(closed.len(), set.interval_count());
    for &(lo, hi) in &closed {
        assert!(lo <= hi, "inverted closed interval ({lo}, {hi})");
    }
    for pair in closed.windows(2) {
        let (_, prev_hi) = pair[0];
        let (next_lo, _) = pair[1];
        assert!(
            prev_hi < next_lo && prev_hi.checked_add(1) != Some(next_lo),
            "non-coalesced adjacent or overlapping closed intervals: {pair:?}"
        );
    }
}

fn oracle_point_map(specs: &[BoundIntervalSpec]) -> BTreeMap<i8, RepVal> {
    // Step 1: last-writer-wins at every point in -128..=127.
    let mut raw_points: BTreeMap<i8, RepVal> = BTreeMap::new();
    for &spec in specs {
        let iv = spec.to_interval();
        if iv.is_empty() {
            continue;
        }
        let val = spec.rep_val();
        for pt in i8::MIN..=i8::MAX {
            if iv.contains(&pt) {
                raw_points.insert(pt, val);
            }
        }
    }
    // Step 2: adjacent points with equal bucket keep the leftmost surviving run's tag.
    let mut coalesced: BTreeMap<i8, RepVal> = BTreeMap::new();
    let mut active: Option<(i8, RepVal)> = None;
    for (pt, val) in raw_points {
        let rep = match active {
            Some((prev_pt, left_val)) if prev_pt.checked_add(1) == Some(pt) && left_val == val => {
                active = Some((pt, left_val));
                left_val
            }
            _ => {
                active = Some((pt, val));
                val
            }
        };
        coalesced.insert(pt, rep);
    }
    coalesced
}

fn assert_map_matches_oracle(
    map: &FrozenIntervalMap<i8, RepVal>,
    oracle: &BTreeMap<i8, RepVal>,
    check_rep_tags: bool,
) {
    for pt in i8::MIN..=i8::MAX {
        let got = map.get(&pt).copied();
        let exp = oracle.get(&pt).copied();
        assert_eq!(got, exp, "map bucket mismatch at {pt}");
        if check_rep_tags && let (Some(g), Some(e)) = (got, exp) {
            assert_eq!(
                g.tag, e.tag,
                "left-representative tag mismatch at {pt}: got {g:?}, expected {e:?}"
            );
        }
    }
    assert_eq!(map.is_empty(), oracle.is_empty());
    assert_eq!(map.checked_count(), Some(oracle.len() as u128));

    let entries: Vec<(Interval<i8>, RepVal)> = map.entries().map(|(iv, &val)| (iv, val)).collect();
    assert_eq!(entries.len(), map.entry_count());
    for (iv, _) in &entries {
        assert!(!iv.is_empty(), "FrozenIntervalMap stored empty entry");
    }
    for pair in entries.windows(2) {
        let (left_iv, left_val) = &pair[0];
        let (right_iv, right_val) = &pair[1];
        assert!(left_iv.hi() <= right_iv.lo(), "overlapping map entries");
        if left_iv.hi() == right_iv.lo() {
            assert_ne!(
                left_val, right_val,
                "adjacent equal values were not coalesced in FrozenIntervalMap"
            );
        }
    }

    let key_oracle: BTreeSet<i8> = oracle.keys().copied().collect();
    assert_set_matches_oracle(&map.key_set(), &key_oracle);
    let gap_oracle: BTreeSet<i8> = (i8::MIN..=i8::MAX)
        .filter(|pt| !oracle.contains_key(pt))
        .collect();
    assert_set_matches_oracle(&map.gaps(), &gap_oracle);
}

/// Runs the exhaustive 256-point `i8` disjoint interval set and map oracle.
pub fn run_disjoint_interval_case(case: &DisjointIntervalCase) {
    let left_intervals: Vec<Interval<i8>> = case.left.iter().map(|s| s.to_interval()).collect();
    let right_intervals: Vec<Interval<i8>> = case.right.iter().map(|s| s.to_interval()).collect();

    let mut left_oracle = BTreeSet::new();
    for iv in &left_intervals {
        for pt in i8::MIN..=i8::MAX {
            if iv.contains(&pt) {
                left_oracle.insert(pt);
            }
        }
    }
    let mut right_oracle = BTreeSet::new();
    for iv in &right_intervals {
        for pt in i8::MIN..=i8::MAX {
            if iv.contains(&pt) {
                right_oracle.insert(pt);
            }
        }
    }

    let left_set = FrozenIntervalSet::from_intervals(case.left.iter().map(|s| s.to_bounds()));
    let right_set = FrozenIntervalSet::from_intervals(right_intervals.iter().cloned());
    assert_set_matches_oracle(&left_set, &left_oracle);
    assert_set_matches_oracle(&right_set, &right_oracle);

    // Boolean set algebra & predicates.
    let union_oracle: BTreeSet<i8> = left_oracle.union(&right_oracle).copied().collect();
    let inter_oracle: BTreeSet<i8> = left_oracle.intersection(&right_oracle).copied().collect();
    let diff_oracle: BTreeSet<i8> = left_oracle.difference(&right_oracle).copied().collect();
    let sym_oracle: BTreeSet<i8> = left_oracle
        .symmetric_difference(&right_oracle)
        .copied()
        .collect();
    let comp_oracle: BTreeSet<i8> = (i8::MIN..=i8::MAX)
        .filter(|pt| !left_oracle.contains(pt))
        .collect();

    let union_set = left_set.union(&right_set);
    let inter_set = left_set.intersection(&right_set);
    let diff_set = left_set.difference(&right_set);
    let sym_set = left_set.symmetric_difference(&right_set);
    let comp_set = left_set.complement();

    assert_set_matches_oracle(&union_set, &union_oracle);
    assert_set_matches_oracle(&inter_set, &inter_oracle);
    assert_set_matches_oracle(&diff_set, &diff_oracle);
    assert_set_matches_oracle(&sym_set, &sym_oracle);
    assert_set_matches_oracle(&comp_set, &comp_oracle);

    assert_eq!(
        left_set.is_subset(&right_set),
        left_oracle.is_subset(&right_oracle)
    );
    assert_eq!(
        left_set.is_superset(&right_set),
        left_oracle.is_superset(&right_oracle)
    );
    assert_eq!(
        left_set.is_disjoint(&right_set),
        left_oracle.is_disjoint(&right_oracle)
    );
    assert_eq!(left_set == right_set, left_oracle == right_oracle);
    assert_eq!(comp_set.complement(), left_set);

    // Mutable IntervalSet mutations & freeze/thaw round-trip.
    let mut mut_set = IntervalSet::from(&left_set);
    let mut mut_oracle = left_oracle.clone();
    for &(do_insert, value) in &case.point_edits {
        if do_insert {
            assert_eq!(mut_set.insert(value), mut_oracle.insert(value));
        } else {
            assert_eq!(mut_set.remove(&value), mut_oracle.remove(&value));
        }
    }
    let frozen_mut = mut_set.freeze();
    assert_set_matches_oracle(&frozen_mut, &mut_oracle);
    let comp_mut = mut_set.complement().freeze();
    assert_eq!(comp_mut, frozen_mut.complement());

    // FrozenIntervalMap, RawIntervalMap::normalize, try_from_disjoint, and mutable IntervalMap.
    let left_map_oracle = oracle_point_map(&case.left);
    let left_map =
        FrozenIntervalMap::from_entries(case.left.iter().map(|s| (s.to_bounds(), s.rep_val())));
    assert_map_matches_oracle(&left_map, &left_map_oracle, true);

    let uncoalesced = RawIntervalMap::from_entries_by(
        case.left.iter().map(|s| (s.to_interval(), s.rep_val())),
        |_, _| false,
    );
    let normalized = uncoalesced.normalize();
    assert_eq!(normalized, left_map);
    assert_map_matches_oracle(&normalized, &left_map_oracle, true);

    // Mutable IntervalMap range overwrites and deletes (coalesced modulo Eq at each step).
    let mut mut_map: IntervalMap<i8, RepVal> = IntervalMap::empty();
    for spec in &case.left {
        mut_map.insert(spec.to_interval(), spec.rep_val());
    }
    assert_eq!(mut_map.freeze(), left_map);
    if let Some(first_right) = case.right.first() {
        let rem_iv = first_right.to_interval();
        mut_map.remove(rem_iv);
        let mut after_remove = left_map_oracle.clone();
        for pt in i8::MIN..=i8::MAX {
            if rem_iv.contains(&pt) {
                after_remove.remove(&pt);
            }
        }
        let frozen_after_remove = FrozenIntervalMap::from(mut_map);
        assert_map_matches_oracle(&frozen_after_remove, &after_remove, false);
    }

    // Disjoint move-only (`!Clone`) construction + overlap payload preservation.
    let disjoint_inputs: Vec<(Interval<i8>, MoveRepVal)> = left_map
        .entries()
        .map(|(iv, &val)| (iv, MoveRepVal(val)))
        .collect();
    let expected_tags: Vec<u16> = disjoint_inputs.iter().map(|(_, v)| v.0.tag).collect();
    let rebuilt = FrozenIntervalMap::try_from_disjoint(disjoint_inputs)
        .expect("canonical FrozenIntervalMap entries are disjoint");
    let rebuilt_tags: Vec<u16> = rebuilt.entries().map(|(_, v)| v.0.tag).collect();
    assert_eq!(rebuilt_tags, expected_tags);

    if rebuilt.entry_count() > 0 {
        let mut overlapping: Vec<(Interval<i8>, MoveRepVal)> = rebuilt
            .entries()
            .map(|(iv, v)| (iv, MoveRepVal(v.0)))
            .collect();
        let dup_iv = overlapping[0].0;
        overlapping.push((
            dup_iv,
            MoveRepVal(RepVal {
                bucket: 3,
                tag: 0xDEAD,
            }),
        ));
        let expected_len = overlapping.len();
        let err = FrozenIntervalMap::try_from_disjoint(overlapping)
            .expect_err("duplicate non-empty interval must reject on overlap");
        let (recovered, witness) = err.into_parts();
        assert_eq!(recovered.len(), expected_len);
        assert!(!witness.interval.is_empty());
        assert_eq!(recovered.last().map(|(_, v)| v.0.tag), Some(0xDEAD));
    }

    // Binary align_with against right map.
    let right_map_oracle = oracle_point_map(&case.right);
    let right_map =
        FrozenIntervalMap::from_entries(case.right.iter().map(|s| (s.to_interval(), s.rep_val())));
    assert_map_matches_oracle(&right_map, &right_map_oracle, true);
    let merged = left_map.align_with(&right_map, |slot| match slot {
        frost::interval::map::Aligned::Both(l, r) => Some(l.bucket ^ r.bucket),
        frost::interval::map::Aligned::Left(l) => Some(l.bucket),
        frost::interval::map::Aligned::Right(r) => Some(r.bucket),
    });
    for pt in i8::MIN..=i8::MAX {
        let exp = match (left_map_oracle.get(&pt), right_map_oracle.get(&pt)) {
            (Some(l), Some(r)) => Some(l.bucket ^ r.bucket),
            (Some(l), None) => Some(l.bucket),
            (None, Some(r)) => Some(r.bucket),
            (None, None) => None,
        };
        assert_eq!(merged.get(&pt).copied(), exp);
    }
}

fn char_from_seam_offset(offset: u8) -> char {
    let idx = u32::from(offset % 32);
    if idx < 16 {
        char::from_u32(0xD7F0 + idx).expect("below surrogate range")
    } else {
        char::from_u32(0xE000 + (idx - 16)).expect("above surrogate range")
    }
}

/// Runs the integer-interval conversion bridge differential oracle across `i16`,
/// `char` UTF-16 surrogate boundaries, and `{u64::MAX}` high-word storage edges.
pub fn run_integer_bridge_case(case: &IntegerBridgeCase) {
    let source_policy = case.source_mode.to_policy();
    let target_policy = case.target_mode.to_policy();

    // 1. Arbitrary i16 set across configured source & target IntSetPolicy modes.
    let int_set = FrozenIntSet::try_from_iter(case.i16_values.iter().copied(), source_policy)
        .expect("generous limits accept bounded i16 fuzz input");
    let expected_i16: Vec<i16> = int_set.iter().collect();

    let iv_from_method = FrozenIntervalSet::from_int_set(&int_set);
    let iv_from_borrow = FrozenIntervalSet::from(&int_set);
    let iv_from_owned = FrozenIntervalSet::from(int_set.clone());
    assert_eq!(iv_from_method, iv_from_borrow);
    assert_eq!(iv_from_method, iv_from_owned);

    let iv_members: Vec<i16> = iv_from_method.iter().collect();
    assert_eq!(iv_members, expected_i16);
    assert_eq!(iv_from_method.count(), u128::from(int_set.cardinality()));

    let sufficient_cap = expected_i16.len() + usize::from(case.cap_slack);
    let bridge_policy = IntBridgePolicy::new(sufficient_cap, target_policy);
    let round_trip = iv_from_method
        .try_to_int_set(bridge_policy)
        .expect("sufficient member budget must succeed");
    assert_eq!(round_trip, int_set);

    let via_borrowed_plan: FrozenIntSet<i16> = (&iv_from_method)
        .try_freeze_with(bridge_policy)
        .expect("borrowed TryFreezeWith bridge plan must succeed");
    assert_eq!(via_borrowed_plan, int_set);

    let via_owned_plan: FrozenIntSet<i16> = iv_from_method
        .clone()
        .try_freeze_with(bridge_policy)
        .expect("owned TryFreezeWith bridge plan must succeed");
    assert_eq!(via_owned_plan, int_set);

    if !expected_i16.is_empty() {
        let too_small = expected_i16.len() - 1;
        let tight_policy = IntBridgePolicy::new(too_small, target_policy);
        assert_eq!(
            iv_from_method.try_to_int_set(tight_policy),
            Err(IntBridgeError::MemberLimitExceeded {
                max_members: too_small
            })
        );
        let rejected = iv_from_method
            .clone()
            .try_freeze_with(tight_policy)
            .expect_err("owned TryFreezeWith must reject under tight cap");
        let (recovered_source, err) = rejected.into_parts();
        assert_eq!(recovered_source, iv_from_method);
        assert_eq!(
            err,
            IntBridgeError::MemberLimitExceeded {
                max_members: too_small
            }
        );
    }

    // 2. char UTF-16 surrogate seam ('\u{D7F0}'..='\u{D7FF}' and '\u{E000}'..='\u{E00F}').
    let chars: Vec<char> = case
        .char_offsets
        .iter()
        .copied()
        .map(char_from_seam_offset)
        .collect();
    let char_int_set = FrozenIntSet::try_from_iter(chars, source_policy)
        .expect("generous limits accept valid scalar values");
    let char_iv_set = FrozenIntervalSet::from_int_set(&char_int_set);
    let char_iv_members: Vec<char> = char_iv_set.iter().collect();
    let expected_chars: Vec<char> = char_int_set.iter().collect();
    assert_eq!(char_iv_members, expected_chars);
    for &ch in &char_iv_members {
        let code = u32::from(ch);
        assert!(
            !(0xD800..=0xDFFF).contains(&code),
            "surrogate code point leaked through char interval bridge: {code:#X}"
        );
    }
    if char_int_set.contains(&'\u{D7FF}') && char_int_set.contains(&'\u{E000}') {
        // Adjacent domain values across the surrogate gap must coalesce into the same span.
        let closed = char_iv_set.closed_intervals();
        assert!(
            closed
                .iter()
                .any(|&(lo, hi)| lo <= '\u{D7FF}' && hi >= '\u{E000}'),
            "'\u{D7FF}' and '\u{E000}' failed to coalesce into one closed interval: {closed:?}"
        );
    }
    let char_round_trip = char_iv_set
        .try_to_int_set(IntBridgePolicy::new(expected_chars.len(), target_policy))
        .expect("exact char member cap must succeed");
    assert_eq!(char_round_trip, char_int_set);

    // 3. u64 high-boundary values near u64::MAX (including singleton {u64::MAX}).
    if !case.high_u64_offsets.is_empty() {
        let high_u64s: Vec<u64> = case
            .high_u64_offsets
            .iter()
            .map(|&off| u64::MAX - u64::from(off))
            .collect();
        let u64_int_set = FrozenIntSet::try_from_iter(high_u64s, source_policy)
            .expect("generous limits accept high-edge u64 values");
        let u64_iv_set = FrozenIntervalSet::from_int_set(&u64_int_set);
        let expected_u64: Vec<u64> = u64_int_set.iter().collect();
        let got_u64: Vec<u64> = u64_iv_set.iter().collect();
        assert_eq!(got_u64, expected_u64);
        let u64_round_trip = u64_iv_set
            .try_to_int_set(IntBridgePolicy::new(expected_u64.len(), target_policy))
            .expect("exact high-edge u64 member cap must succeed");
        assert_eq!(u64_round_trip, u64_int_set);
    }
}

/// Fuzz entry point for `disjoint_interval_algebra`.
pub fn check_disjoint_interval_algebra(data: &[u8]) {
    let mut unstructured = Unstructured::new(data);
    if let Ok(case) = DisjointIntervalCase::arbitrary(&mut unstructured) {
        run_disjoint_interval_case(&case);
    }
}

/// Fuzz entry point for `integer_interval_bridge`.
pub fn check_integer_interval_bridge(data: &[u8]) {
    let mut unstructured = Unstructured::new(data);
    if let Ok(case) = IntegerBridgeCase::arbitrary(&mut unstructured) {
        run_integer_bridge_case(&case);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED_NINE_BOUNDS: &[u8] =
        include_bytes!("../corpus/disjoint_interval_algebra/seed-nine-bounds-overlap");
    const SEED_REP_COALESCE: &[u8] =
        include_bytes!("../corpus/disjoint_interval_algebra/seed-adjacent-rep-coalesce");
    const SEED_BRIDGE_POLICIES: &[u8] =
        include_bytes!("../corpus/integer_interval_bridge/seed-bridge-all-policies");
    const SEED_SURROGATES_U64_MAX: &[u8] =
        include_bytes!("../corpus/integer_interval_bridge/seed-char-surrogates-and-u64-max");

    #[test]
    fn disjoint_interval_algebra_seed_corpus_and_nine_bound_edges() {
        for seed in [SEED_NINE_BOUNDS, SEED_REP_COALESCE] {
            let mut u = Unstructured::new(seed);
            let case = DisjointIntervalCase::arbitrary(&mut u).expect("seed must decode");
            assert!(!case.left.is_empty(), "seed left operand must be non-empty");
            assert!(
                !case.right.is_empty(),
                "seed right operand must be non-empty"
            );
            run_disjoint_interval_case(&case);
        }

        // Explicitly exercise all nine (Bound, Bound) combinations and i8 extrema.
        let mut left = Vec::new();
        let mut right = Vec::new();
        for shape in 0u8..9 {
            left.push(BoundIntervalSpec {
                shape,
                lo: -64 + i8::try_from(shape).unwrap_or(0) * 7,
                hi: -20 + i8::try_from(shape).unwrap_or(0) * 9,
                bucket: shape % 3,
                tag: u16::from(shape) + 100,
            });
            right.push(BoundIntervalSpec {
                shape: 8 - shape,
                lo: -40 + i8::try_from(shape).unwrap_or(0) * 8,
                hi: 30 + i8::try_from(shape).unwrap_or(0) * 8,
                bucket: (shape + 1) % 3,
                tag: u16::from(shape) + 200,
            });
        }
        // Adjacent equal-bucket intervals verifying left-representative tag retention.
        left.push(BoundIntervalSpec {
            shape: 0,
            lo: 100,
            hi: 105,
            bucket: 2,
            tag: 0x1111,
        });
        left.push(BoundIntervalSpec {
            shape: 0,
            lo: 106,
            hi: 112,
            bucket: 2,
            tag: 0x2222,
        });
        // Extrema intervals touching i8::MIN and i8::MAX.
        right.push(BoundIntervalSpec {
            shape: 0,
            lo: i8::MIN,
            hi: i8::MIN + 3,
            bucket: 1,
            tag: 0x3333,
        });
        right.push(BoundIntervalSpec {
            shape: 0,
            lo: i8::MAX - 3,
            hi: i8::MAX,
            bucket: 1,
            tag: 0x4444,
        });

        run_disjoint_interval_case(&DisjointIntervalCase {
            left,
            right,
            point_edits: vec![
                (true, i8::MIN),
                (false, 0),
                (true, 105),
                (false, 106),
                (true, i8::MAX),
            ],
        });
    }

    #[test]
    fn integer_interval_bridge_seed_corpus_and_all_policy_pairs() {
        for seed in [SEED_BRIDGE_POLICIES, SEED_SURROGATES_U64_MAX] {
            let mut u = Unstructured::new(seed);
            let case = IntegerBridgeCase::arbitrary(&mut u).expect("seed must decode");
            assert!(
                !case.i16_values.is_empty() || !case.high_u64_offsets.is_empty(),
                "seed must exercise non-empty integer sets"
            );
            run_integer_bridge_case(&case);
        }

        // Sweep all 5 x 5 = 25 source/target IntSetPolicy combinations across
        // sparse, contiguous, surrogate-bridging char, and {u64::MAX} trailing runs.
        let sample_i16 = vec![i16::MIN, i16::MIN + 1, -5, -4, -3, 0, 2, 4, 1024, i16::MAX];
        let surrogate_seam_offsets = vec![14, 15, 16, 17, 0, 31];
        let high_u64_offsets = vec![0, 1, 2, 63, 64, 65, 127, 128, 255];

        for source_mode in PolicyMode::ALL {
            for target_mode in PolicyMode::ALL {
                run_integer_bridge_case(&IntegerBridgeCase {
                    source_mode,
                    target_mode,
                    cap_slack: 3,
                    i16_values: sample_i16.clone(),
                    char_offsets: surrogate_seam_offsets.clone(),
                    high_u64_offsets: high_u64_offsets.clone(),
                });
                // Empty and singleton {u64::MAX} edge case across every backend pair.
                run_integer_bridge_case(&IntegerBridgeCase {
                    source_mode,
                    target_mode,
                    cap_slack: 0,
                    i16_values: Vec::new(),
                    char_offsets: vec![15, 16],
                    high_u64_offsets: vec![0],
                });
            }
        }
    }
}
