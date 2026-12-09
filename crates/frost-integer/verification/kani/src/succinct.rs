//! Public-API proofs for succinct layout, counted queries, and monotone extrema.

extern crate alloc;

use self::alloc::vec;
use frost_integer::succinct::{
    FrozenEliasFanoSet, FrozenRankSelectBitSet, ProbeCounts, RankSelectLayout,
};

fn layout_cap(universe: u64) {
    let max = u64::from(u32::MAX);
    let layout = RankSelectLayout::for_universe(universe);
    if universe <= max {
        let layout = layout.unwrap();
        assert_eq!(u64::from(layout.universe_len), universe);
        assert_eq!(u64::from(layout.words), universe.div_ceil(64));
        assert_eq!(u64::from(layout.rank_superblocks), universe.div_ceil(512));
    } else {
        assert_eq!(layout.unwrap_err().universe_len, universe);
    }
}

fn small_bitset(word: u8, size: u8, probe: usize, index: u8) {
    let len = usize::from(size % 9);
    let bits = FrozenRankSelectBitSet::try_from_words(len, vec![u64::from(word)]).unwrap();
    let clamped = probe.min(len);
    let rank = (0..clamped).filter(|&pos| word & (1 << pos) != 0).count();
    let mut counts = ProbeCounts::default();
    assert_eq!(bits.rank1_counted(probe, &mut counts), rank);
    assert!(counts.total() <= 9);
    let mut counts = ProbeCounts::default();
    assert_eq!(bits.rank0_counted(probe, &mut counts), clamped - rank);
    assert!(counts.total() <= 9);
    for one in [false, true] {
        let index = usize::from(index % 10);
        let expected = (0..len)
            .filter(|&pos| (word & (1 << pos) != 0) == one)
            .nth(index);
        let mut counts = ProbeCounts::default();
        let actual = if one {
            bits.select1_counted(index, &mut counts)
        } else {
            bits.select0_counted(index, &mut counts)
        };
        assert_eq!(actual, expected);
        assert!(counts.total() <= 20);
    }
}

fn elias_fano_extrema(base: u64, query: u64) {
    let base = base.min(u64::MAX - 1);
    let set = FrozenEliasFanoSet::try_from_sorted_unique(vec![base, u64::MAX]).unwrap();
    assert_eq!(set.len(), 2);
    assert_eq!(set.select(0), Some(base));
    assert_eq!(set.select(1), Some(u64::MAX));
    assert_eq!(set.select(2), None);
    assert!(set.iter().eq([base, u64::MAX]));
    assert_eq!(set.rank(&query), usize::from(base < query));
    let next = if query <= base { base } else { u64::MAX };
    assert_eq!(set.next_geq(&query), Some(next));
}

#[cfg(kani)]
#[cfg_attr(kani, kani::proof)]
#[cfg_attr(kani, kani::unwind(2))]
fn layout_rejects_above_u32_max_without_allocating() {
    layout_cap(kani::any());
}

#[cfg(kani)]
#[cfg_attr(kani, kani::proof)]
#[cfg_attr(kani, kani::unwind(16))]
fn small_rank_select_clamps_and_obeys_counted_bounds() {
    // Concrete (len, word) pairs keep directory Vec sizes concrete in CBMC
    // while `probe` (full `usize`) and `index` stay symbolic.
    const CASES: [(u8, u8); 9] = [
        (0, 0xFF),
        (1, 0x00),
        (1, 0x01),
        (4, 0x05),
        (4, 0xFA),
        (8, 0x00),
        (8, 0x55),
        (8, 0x81),
        (8, 0xFF),
    ];
    let probe: usize = kani::any();
    let index: u8 = kani::any();
    for &(len, word) in &CASES {
        small_bitset(word, len, probe, index);
    }
}

#[cfg(kani)]
#[cfg_attr(kani, kani::proof)]
#[cfg_attr(kani, kani::unwind(16))]
fn elias_fano_extreme_span_preserves_rank_and_selection() {
    // Concrete extreme bases keep `low_width` and directory Vec sizes concrete
    // across zero-word, one-word, and two-word low-bit spans while `query`
    // stays symbolic over all `u64` values.
    const BASES: [u64; 8] = [
        0,
        1,
        2,
        1 << 31,
        1 << 63,
        u64::MAX - 4,
        u64::MAX - 2,
        u64::MAX - 1,
    ];
    let query: u64 = kani::any();
    for &base in &BASES {
        elias_fano_extrema(base, query);
    }
}

#[test]
fn native_layout_cap_controls() {
    for universe in [
        0,
        511,
        512,
        513,
        u64::from(u32::MAX),
        u64::from(u32::MAX) + 1,
        u64::MAX,
    ] {
        layout_cap(universe);
    }
}

#[test]
fn native_counted_rank_select_controls() {
    for word in [0, 1, 0x80, 0x55, u8::MAX] {
        for len in 0..=8 {
            for probe in [0, 1, 7, 8, 9, usize::MAX] {
                for index in 0..10 {
                    small_bitset(word, len, probe, index);
                }
            }
        }
    }
}

#[test]
fn native_elias_fano_extrema_controls() {
    for base in [0, 1, 1 << 63, u64::MAX - 1, u64::MAX] {
        for query in [
            0,
            1,
            base.saturating_sub(1),
            base,
            base.saturating_add(1),
            u64::MAX,
        ] {
            elias_fano_extrema(base, query);
        }
    }
}
