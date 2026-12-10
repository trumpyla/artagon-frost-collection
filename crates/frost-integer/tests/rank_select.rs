//! `FrozenRankSelectBitSet`: answers against a bit-array oracle, the probe
//! limits of `rank` and `select`, the universe cap and the size limit.
//!
//! A probe is one indexed read of a stored array. The `*_counted` queries run
//! the code of the plain queries, so their counts are the cost of the plain
//! queries.
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use frost_integer::SnapshotValue;
use frost_integer::read::{BatchContains, Cardinality, SetContains, ValueElements};
use frost_integer::succinct::{
    CapacityExceeded, FrozenRankSelectBitSet, ProbeCounts, RankSelectLayout,
};
use frost_test_support::exotic_workloads::{
    BITSET_UNIVERSE_1M, BITSET_UNIVERSE_256K, RankSelectBitSetCorpus, dense_long_one_runs_bitset,
    sparse_long_zero_runs_bitset,
};

const RANK_PROBE_LIMIT: u32 = 9;
const SELECT_PROBE_LIMIT: u32 = 20;
const SUPERBLOCK_BITS: usize = 512;

/// Deterministic `splitmix64` stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn pack(bits: &[bool]) -> Vec<u64> {
    let mut words = vec![0_u64; bits.len().div_ceil(64)];
    for (pos, _) in bits.iter().enumerate().filter(|(_, bit)| **bit) {
        words[pos / 64] |= 1 << (pos % 64);
    }
    words
}

/// Checks every query of `bits` against the plain bit array `oracle`, and
/// returns the greatest probe counts seen for `rank` and for `select`.
fn check_against_oracle(bits: &FrozenRankSelectBitSet, oracle: &[bool]) -> (u32, u32) {
    let universe = oracle.len();
    let ones: Vec<usize> = (0..universe).filter(|&pos| oracle[pos]).collect();
    let zeros: Vec<usize> = (0..universe).filter(|&pos| !oracle[pos]).collect();
    assert_eq!(bits.universe_len(), universe);
    assert_eq!(bits.cardinality(), ones.len());
    assert_eq!(bits.count_zeros(), zeros.len());
    assert!(bits.values().eq(ones.iter().copied()));
    assert_eq!(bits.values().len(), ones.len());

    let (mut rank_max, mut select_max) = (0, 0);
    let mut ones_before = 0;
    for pos in 0..=universe + 70 {
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.rank1_counted(pos, &mut probes),
            ones_before,
            "rank1({pos})"
        );
        rank_max = rank_max.max(probes.total());
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.rank0_counted(pos, &mut probes),
            pos.min(universe) - ones_before,
            "rank0({pos})"
        );
        rank_max = rank_max.max(probes.total());
        assert_eq!(bits.rank1(pos), ones_before);
        assert_eq!(bits.rank0(pos), pos.min(universe) - ones_before);
        let member = oracle.get(pos).copied().unwrap_or(false);
        assert_eq!(bits.contains(pos), member, "contains({pos})");
        ones_before += usize::from(member);
    }
    for (index, &pos) in ones.iter().enumerate() {
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.select1_counted(index, &mut probes),
            Some(pos),
            "select1({index})"
        );
        select_max = select_max.max(probes.total());
        assert_eq!(bits.select1(index), Some(pos));
    }
    for (index, &pos) in zeros.iter().enumerate() {
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.select0_counted(index, &mut probes),
            Some(pos),
            "select0({index})"
        );
        select_max = select_max.max(probes.total());
        assert_eq!(bits.select0(index), Some(pos));
    }
    // Out-of-range selects answer `None` and read nothing.
    for extra in [0, 1, 1_024, usize::MAX / 2] {
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.select1_counted(ones.len().saturating_add(extra), &mut probes),
            None
        );
        assert_eq!(
            bits.select0_counted(zeros.len().saturating_add(extra), &mut probes),
            None
        );
        assert_eq!(probes.total(), 0);
    }
    (rank_max, select_max)
}

fn patterns(universe: usize, rng: &mut Rng) -> Vec<Vec<bool>> {
    let mut out = vec![
        vec![false; universe],
        vec![true; universe],
        (0..universe).map(|pos| pos % 2 == 0).collect(),
        (0..universe).map(|pos| pos % 64 == 63).collect(),
        (0..universe).map(|pos| pos + 1 == universe).collect(),
    ];
    for threshold in [u64::MAX / 16, u64::MAX / 2, u64::MAX / 16 * 15] {
        out.push((0..universe).map(|_| rng.next() < threshold).collect());
    }
    out
}

#[test]
fn every_universe_up_to_256_matches_the_bit_array_oracle() {
    let mut rng = Rng(0x5EED_0001);
    for universe in 0..=256 {
        for oracle in patterns(universe, &mut rng) {
            let bits = FrozenRankSelectBitSet::try_from_words(universe, pack(&oracle)).unwrap();
            let (rank_max, select_max) = check_against_oracle(&bits, &oracle);
            assert!(rank_max <= RANK_PROBE_LIMIT, "universe {universe}");
            assert!(select_max <= SELECT_PROBE_LIMIT, "universe {universe}");
            let positions = (0..universe).filter(|&pos| oracle[pos]);
            assert_eq!(
                FrozenRankSelectBitSet::try_from_ones(universe, positions).unwrap(),
                bits
            );
        }
    }
}

#[test]
fn word_and_superblock_seams_match_the_bit_array_oracle() {
    let mut rng = Rng(0x5EED_0002);
    for universe in [511, 512, 513, 1_023, 1_024, 1_025, 4_096, 4_097, 20_000] {
        for oracle in patterns(universe, &mut rng) {
            let bits = FrozenRankSelectBitSet::try_from_words(universe, pack(&oracle)).unwrap();
            let (rank_max, select_max) = check_against_oracle(&bits, &oracle);
            assert!(rank_max <= RANK_PROBE_LIMIT, "universe {universe}");
            assert!(select_max <= SELECT_PROBE_LIMIT, "universe {universe}");
        }
    }
}

#[test]
fn bits_at_or_after_the_universe_are_not_members() {
    let from_words = FrozenRankSelectBitSet::try_from_words(70, vec![u64::MAX; 4]).unwrap();
    assert_eq!(from_words.universe_len(), 70);
    assert_eq!(from_words.cardinality(), 70);
    assert_eq!(from_words.count_zeros(), 0);
    assert_eq!(from_words.as_words(), [u64::MAX, 0x3F]);
    assert_eq!(from_words.rank1(70), 70);
    assert_eq!(from_words.rank1(usize::MAX), 70);
    assert_eq!(from_words.rank0(usize::MAX), 0);
    assert_eq!(from_words.select1(70), None);
    assert_eq!(from_words.select0(0), None);
    assert!(!from_words.contains(70));
    let mut vals = from_words.values();
    assert_eq!(vals.next(), Some(0));
    assert_eq!(vals.next(), Some(1));
    assert_eq!(
        vals.clone().collect::<Vec<_>>(),
        (2..70_usize).collect::<Vec<_>>()
    );
    assert_eq!(vals.collect::<Vec<_>>(), (2..70_usize).collect::<Vec<_>>());

    // Missing words are zero, and positions repeat or lie outside.
    let short = FrozenRankSelectBitSet::try_from_words(200, vec![0b101]).unwrap();
    let from_ones = FrozenRankSelectBitSet::try_from_ones(200, [2, 0, 2, 200, 9_999]).unwrap();
    assert_eq!(short, from_ones);
    assert_eq!(short.as_words().len(), 4);
    assert_eq!(short.cardinality(), 2);
    assert_eq!(short.select0(197), Some(199));
    assert_eq!(short.select0(198), None);

    let empty = FrozenRankSelectBitSet::new();
    assert_eq!(empty, FrozenRankSelectBitSet::default());
    assert_eq!((empty.universe_len(), empty.cardinality()), (0, 0));
    assert_eq!((empty.rank1(5), empty.rank0(5)), (0, 0));
    assert_eq!((empty.select1(0), empty.select0(0)), (None, None));
}

/// Checks a long-run corpus and returns the greatest `rank` and `select`
/// probe counts.
fn check_corpus(corpus: &RankSelectBitSetCorpus) -> (u32, u32) {
    let bits =
        FrozenRankSelectBitSet::try_from_words(corpus.universe_len, corpus.words.clone()).unwrap();
    let universe = corpus.universe_len;
    assert_eq!(bits.universe_len(), universe);
    assert_eq!(bits.cardinality(), corpus.ones_count);
    assert_eq!(bits.count_zeros(), corpus.zeros_count);
    assert!(
        bits.values()
            .eq(corpus.set_bits.iter().map(|&pos| pos as usize))
    );

    let (mut rank_max, mut select_max) = (0, 0);
    let mut ones = corpus.set_bits.iter().map(|&pos| pos as usize).peekable();
    let (mut ones_before, mut zeros_before) = (0, 0);
    for pos in 0..universe {
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.rank1_counted(pos, &mut probes),
            ones_before,
            "rank1({pos})"
        );
        rank_max = rank_max.max(probes.total());
        let mut probes = ProbeCounts::default();
        assert_eq!(
            bits.rank0_counted(pos, &mut probes),
            zeros_before,
            "rank0({pos})"
        );
        rank_max = rank_max.max(probes.total());

        let mut probes = ProbeCounts::default();
        if ones.next_if_eq(&pos).is_some() {
            assert_eq!(bits.select1_counted(ones_before, &mut probes), Some(pos));
            ones_before += 1;
        } else {
            assert_eq!(bits.select0_counted(zeros_before, &mut probes), Some(pos));
            zeros_before += 1;
        }
        select_max = select_max.max(probes.total());
    }
    for &pos in &corpus.rank_probe_positions {
        let expected = corpus.set_bits.partition_point(|&bit| (bit as usize) < pos);
        assert_eq!(bits.rank1(pos), expected, "rank1({pos})");
        assert_eq!(
            bits.rank0(pos),
            pos.min(universe) - expected,
            "rank0({pos})"
        );
    }
    assert_eq!(bits.select1(corpus.ones_count), None);
    assert_eq!(bits.select0(corpus.zeros_count), None);
    assert!(
        bits.heap_bytes() * 8 * 4 <= universe * 5,
        "{} bytes for {universe} bits is more than 1.25 bits per bit",
        bits.heap_bytes()
    );
    (rank_max, select_max)
}

#[test]
fn long_opposite_bit_runs_stay_within_nine_and_twenty_probes() {
    for universe in [BITSET_UNIVERSE_256K, BITSET_UNIVERSE_1M] {
        for corpus in [
            sparse_long_zero_runs_bitset(universe),
            dense_long_one_runs_bitset(universe),
        ] {
            let (rank_max, select_max) = check_corpus(&corpus);
            // `rank` reaches its limit: one superblock count and eight words.
            assert_eq!(rank_max, RANK_PROBE_LIMIT, "universe {universe}");
            assert!(
                select_max <= SELECT_PROBE_LIMIT,
                "universe {universe}: {select_max} select probes"
            );
        }
    }
}

/// A `select1` that scans the words from the start: one probe for each word.
fn linear_select1(words: &[u64], index: usize) -> (Option<usize>, u32) {
    let mut remaining = index;
    let mut probes = 0;
    for (word_index, &word) in words.iter().enumerate() {
        probes += 1;
        let count = word.count_ones() as usize;
        if remaining < count {
            let mut rest = word;
            for _ in 0..remaining {
                rest &= rest - 1;
            }
            return (
                Some(word_index * 64 + rest.trailing_zeros() as usize),
                probes,
            );
        }
        remaining -= count;
    }
    (None, probes)
}

/// The greatest probe count of `select` over `0..count`.
fn greatest_select_probes(count: usize, select: impl Fn(usize) -> (Option<usize>, u32)) -> u32 {
    (0..count).map(|index| select(index).1).max().unwrap_or(0)
}

#[test]
fn a_linear_scan_control_exceeds_the_select_probe_limit() {
    let corpus = sparse_long_zero_runs_bitset(BITSET_UNIVERSE_1M);
    let bits =
        FrozenRankSelectBitSet::try_from_words(corpus.universe_len, corpus.words.clone()).unwrap();
    for index in 0..corpus.ones_count {
        assert_eq!(linear_select1(&corpus.words, index).0, bits.select1(index));
    }
    let indexed = greatest_select_probes(corpus.ones_count, |index| {
        let mut probes = ProbeCounts::default();
        (bits.select1_counted(index, &mut probes), probes.total())
    });
    let linear = greatest_select_probes(corpus.ones_count, |index| {
        linear_select1(&corpus.words, index)
    });
    // The same measurement passes the directory and fails the scan.
    assert!(indexed <= SELECT_PROBE_LIMIT, "{indexed} probes");
    assert!(linear > SELECT_PROBE_LIMIT, "{linear} probes");
    assert_eq!(linear as usize, corpus.words.len());
}

/// 1,024 bits at the last position of superblocks `0..1024`, then 1,023
/// adjacent bits from superblock 1,024, then one bit in `last_superblock`.
fn two_block_pattern(last_superblock: usize) -> (usize, Vec<usize>) {
    let mut positions: Vec<usize> = (0..1_024).map(|sb| sb * SUPERBLOCK_BITS + 511).collect();
    positions.extend((0..1_023).map(|bit| 1_024 * SUPERBLOCK_BITS + bit));
    positions.push(last_superblock * SUPERBLOCK_BITS + 300);
    ((last_superblock + 1) * SUPERBLOCK_BITS, positions)
}

/// Builds the pattern, or its complement, and returns `select` of the
/// pattern's bit value.
fn pattern_select(
    universe: usize,
    positions: &[usize],
    complement: bool,
) -> impl Fn(usize) -> (Option<usize>, ProbeCounts) {
    let mut words = vec![0_u64; universe.div_ceil(64)];
    for &pos in positions {
        words[pos / 64] |= 1 << (pos % 64);
    }
    if complement {
        for word in &mut words {
            *word = !*word;
        }
    }
    let bits = FrozenRankSelectBitSet::try_from_words(universe, words).unwrap();
    assert_eq!(
        if complement {
            bits.count_zeros()
        } else {
            bits.cardinality()
        },
        positions.len()
    );
    move |index| {
        let mut probes = ProbeCounts::default();
        let pos = if complement {
            bits.select0_counted(index, &mut probes)
        } else {
            bits.select1_counted(index, &mut probes)
        };
        (pos, probes)
    }
}

#[test]
fn a_block_is_sparse_from_1025_aligned_superblocks_in_both_polarities() {
    for complement in [false, true] {
        // The second block touches superblocks 1,024..=2,047: 1,024 of them.
        let (universe, positions) = two_block_pattern(2_047);
        let select = pattern_select(universe, &positions, complement);
        for (index, &pos) in positions.iter().enumerate() {
            let (found, probes) = select(index);
            assert_eq!(found, Some(pos), "dense index {index}");
            assert_eq!(probes.select_sparse, 0, "no sparse slot exists");
            assert!(probes.total() <= SELECT_PROBE_LIMIT);
        }
        let (_, last) = select(2_047);
        assert!(
            last.rank_superblocks > 0,
            "a dense block searches the superblocks"
        );

        // One superblock more: 1,025 superblocks, so the block is sparse.
        let (universe, positions) = two_block_pattern(2_048);
        let select = pattern_select(universe, &positions, complement);
        let mut greatest = 0;
        for (index, &pos) in positions.iter().enumerate() {
            let (found, probes) = select(index);
            assert_eq!(found, Some(pos), "index {index}");
            greatest = greatest.max(probes.total());
            if index > 1_024 {
                // Block start, slot owner, position.
                assert_eq!(probes.select_blocks, 1);
                assert_eq!(probes.select_sparse, 2);
                assert_eq!(probes.rank_superblocks + probes.words, 0);
            } else if index % 1_024 == 0 {
                assert_eq!(probes.total(), 1, "a block start is one read");
            }
        }
        // The first block is dense, a sparse slot covers its start, and its
        // bits are in the eighth word of their superblocks: the worst case.
        assert_eq!(greatest, SELECT_PROBE_LIMIT);
        let (_, worst) = select(1_023);
        assert_eq!(
            (
                worst.select_blocks,
                worst.select_sparse,
                worst.rank_superblocks,
                worst.words
            ),
            (1, 1, 10, 8)
        );
    }
}

#[test]
fn the_layout_accepts_u32_max_bits_and_rejects_one_more() {
    let cap = u64::from(u32::MAX);
    assert_eq!(FrozenRankSelectBitSet::MAX_UNIVERSE_LEN, cap);
    let layout = RankSelectLayout::for_universe(cap).unwrap();
    assert_eq!(layout.universe_len, u32::MAX);
    assert_eq!(layout.words, 1 << 26);
    assert_eq!(layout.rank_superblocks, 1 << 23);
    assert_eq!(layout.max_select_blocks, (1 << 22) + 1);
    assert_eq!(layout.max_select_sparse, 2 * 8_191 * 1_024);
    // At most 1.21875 = 39/32 stored bits for each universe bit.
    assert!(layout.max_bits() * 32 <= cap * 39);

    assert_eq!(
        RankSelectLayout::for_universe(cap + 1)
            .unwrap_err()
            .universe_len,
        cap + 1
    );
    assert_eq!(
        RankSelectLayout::for_universe(u64::MAX)
            .unwrap_err()
            .universe_len,
        u64::MAX
    );
    assert_eq!(
        capacity_error(cap + 1).to_string(),
        "a rank/select bit set indexes at most 4294967295 bits, but 4294967296 were requested"
    );

    let empty = RankSelectLayout::for_universe(0).unwrap();
    assert_eq!(empty.max_bits(), 0);
    for universe in [
        BITSET_UNIVERSE_256K as u64,
        524_288,
        524_289,
        BITSET_UNIVERSE_1M as u64,
        (1 << 25) + 7,
        cap,
    ] {
        let layout = RankSelectLayout::for_universe(universe).unwrap();
        assert!(layout.max_bits() * 4 <= universe * 5, "universe {universe}");
    }
}

fn capacity_error(universe_len: u64) -> CapacityExceeded {
    RankSelectLayout::for_universe(universe_len).unwrap_err()
}

#[test]
fn stored_size_stays_within_the_layout_limit() {
    for universe in [BITSET_UNIVERSE_256K, BITSET_UNIVERSE_1M] {
        let layout = RankSelectLayout::for_universe(universe as u64).unwrap();
        for corpus in [
            sparse_long_zero_runs_bitset(universe),
            dense_long_one_runs_bitset(universe),
        ] {
            let bits = FrozenRankSelectBitSet::try_from_words(universe, corpus.words).unwrap();
            assert_eq!(bits.as_words().len(), layout.words as usize);
            assert!(bits.heap_bytes() as u64 * 8 <= layout.max_bits());
        }
    }
    let (universe, positions) = two_block_pattern(2_048);
    let bits = FrozenRankSelectBitSet::try_from_ones(universe, positions).unwrap();
    let layout = RankSelectLayout::for_universe(universe as u64).unwrap();
    assert!(bits.heap_bytes() as u64 * 8 <= layout.max_bits());
    assert!(bits.heap_bytes() * 8 * 4 <= universe * 5);
}

/// A position source that is not `Clone` and counts its drops.
struct Positions {
    values: Vec<usize>,
    drops: Rc<Cell<usize>>,
}

impl Drop for Positions {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

impl IntoIterator for Positions {
    type Item = usize;
    type IntoIter = std::vec::IntoIter<usize>;

    fn into_iter(mut self) -> Self::IntoIter {
        std::mem::take(&mut self.values).into_iter()
    }
}

#[cfg(target_pointer_width = "64")]
#[test]
fn a_universe_above_the_cap_returns_its_input_intact() {
    let above = usize::try_from(FrozenRankSelectBitSet::MAX_UNIVERSE_LEN + 1).unwrap();
    let drops = Rc::new(Cell::new(0));
    let source = Positions {
        values: vec![1, 5, 9],
        drops: Rc::clone(&drops),
    };
    let ptr = source.values.as_ptr();
    // The check precedes every allocation: nothing of 512 MiB is reserved.
    let rejection = FrozenRankSelectBitSet::try_from_ones(above, source).unwrap_err();
    assert_eq!(rejection.error, capacity_error(1 << 32));
    assert_eq!(drops.get(), 0);
    assert_eq!(rejection.input.values, [1, 5, 9]);
    assert_eq!(rejection.input.values.as_ptr(), ptr);
    drop(rejection);
    assert_eq!(drops.get(), 1);

    let words = vec![7_u64, 8, 9];
    let ptr = words.as_ptr();
    let rejection = FrozenRankSelectBitSet::try_from_words(above, words).unwrap_err();
    assert_eq!(rejection.error.universe_len, 1 << 32);
    assert_eq!(rejection.input, [7, 8, 9]);
    assert_eq!(rejection.input.as_ptr(), ptr);
}

#[test]
fn read_traits_agree_with_the_inherent_queries() {
    fn snapshot<T: SnapshotValue>(_: &T) {}
    fn hash(bits: &FrozenRankSelectBitSet) -> u64 {
        let mut hasher = DefaultHasher::new();
        bits.hash(&mut hasher);
        hasher.finish()
    }

    let bits = FrozenRankSelectBitSet::try_from_ones(130, [129, 3, 64]).unwrap();
    snapshot(&bits);
    assert!(SetContains::contains(&bits, &64));
    assert!(!SetContains::contains(&bits, &130));
    let mut out = [false; 4];
    bits.contains_batch(&[3, 4, 129, 500], &mut out);
    assert_eq!(out, [true, false, true, false]);
    assert_eq!(bits.count_present(&[3, 3, 64, 65]), 3);
    assert_eq!(Cardinality::cardinality(&bits), 3);
    assert!(ValueElements::values(&bits).eq([3, 64, 129]));

    // Equality and hashing see the universe length and the members.
    let same = FrozenRankSelectBitSet::try_from_words(130, vec![1 << 3, 1, 2]).unwrap();
    let longer = FrozenRankSelectBitSet::try_from_ones(131, [129, 3, 64]).unwrap();
    assert_eq!(bits, same);
    assert_eq!(hash(&bits), hash(&same));
    assert_eq!(bits.clone(), bits);
    assert_ne!(bits, longer);
    assert_eq!(
        format!("{bits:?}"),
        "FrozenRankSelectBitSet { universe_len: 130, cardinality: 3, .. }"
    );
}
