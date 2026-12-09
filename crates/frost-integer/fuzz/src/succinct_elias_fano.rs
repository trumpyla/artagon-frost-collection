//! Differential checks for succinct integer tables and rank/select bitsets.

use frost::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};
use std::collections::{BTreeMap, BTreeSet};

fn check_keys(keys: &[u64]) {
    let entries: Vec<_> = keys.iter().copied().zip(0..).collect();
    let expected: BTreeMap<_, _> = entries.iter().copied().collect();
    let ordered: BTreeSet<_> = keys.iter().copied().collect();
    let set = FrozenEliasFanoSet::try_from_iter(keys.iter().copied()).unwrap();
    let map = FrozenEliasFanoMap::try_from_iter(entries).unwrap();
    assert!(set.iter().eq(ordered.iter().copied()));
    assert!(
        map.iter()
            .eq(expected.iter().map(|(&key, value)| (key, value)))
    );
    assert_eq!(set.select(ordered.len()), None);

    let adjacent = keys
        .iter()
        .flat_map(|&key| [key.saturating_sub(1), key, key.saturating_add(1)]);
    for query in adjacent.chain([0, 1, u64::MAX]) {
        let rank = ordered.range(..query).count();
        assert_eq!(set.rank(&query), rank);
        assert_eq!(set.contains(&query), ordered.contains(&query));
        assert_eq!(map.get(&query), expected.get(&query));
        assert_eq!(set.next_geq(&query), ordered.range(query..).next().copied());
        assert_eq!(
            set.prev_leq(&query),
            ordered.range(..=query).next_back().copied()
        );
        assert_eq!(set.select(rank), ordered.iter().nth(rank).copied());
    }
}

fn check_bits(universe: usize, ones: impl IntoIterator<Item = usize>) {
    let ones: Vec<_> = ones.into_iter().collect();
    let model: BTreeSet<_> = ones.iter().copied().filter(|&pos| pos < universe).collect();
    let zeros: Vec<_> = (0..universe).filter(|pos| !model.contains(pos)).collect();
    let bits = FrozenRankSelectBitSet::try_from_ones(universe, ones).unwrap();
    assert_eq!(bits.universe_len(), universe);
    assert_eq!(bits.cardinality(), model.len());
    assert_eq!(bits.count_zeros(), zeros.len());
    let mut rank = 0;
    for pos in 0..=universe + 1 {
        assert_eq!(bits.rank1(pos), rank);
        assert_eq!(bits.rank0(pos), pos.min(universe) - rank);
        let present = model.contains(&pos);
        assert_eq!(bits.contains(pos), present);
        rank += usize::from(present);
    }
    assert_eq!(bits.rank1(usize::MAX), model.len());
    assert_eq!(bits.rank0(usize::MAX), zeros.len());
    assert!(
        model
            .iter()
            .copied()
            .enumerate()
            .all(|(r, pos)| bits.select1(r) == Some(pos))
    );
    assert!(
        zeros
            .iter()
            .copied()
            .enumerate()
            .all(|(r, pos)| bits.select0(r) == Some(pos))
    );
    assert_eq!(bits.select1(model.len()), None);
    assert_eq!(bits.select0(zeros.len()), None);
}

fn words(data: &[u8]) -> impl Iterator<Item = u64> + '_ {
    data.chunks(8).take(64).map(|chunk| {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        u64::from_le_bytes(word)
    })
}

/// Exercises succinct collections and rank/select against ordered finite sets.
pub fn check(data: &[u8]) {
    let (header, body) = data.split_at(data.len().min(2));
    let universe = header
        .iter()
        .fold(0usize, |value, &byte| (value << 8) | usize::from(byte))
        % 1026;
    check_keys(&words(body).collect::<Vec<_>>());
    let mask = u64::try_from(universe + 8).unwrap();
    check_bits(
        universe,
        words(body).map(|word| usize::try_from(word % mask).unwrap()),
    );
    check_bits(
        universe,
        (0..universe).filter(|&pos| {
            body.get(pos / 8)
                .is_some_and(|byte| byte & (1 << (pos % 8)) != 0)
        }),
    );
}

#[cfg(test)]
#[test]
fn replay_succinct_elias_fano_corpus() {
    for data in [
        include_bytes!("../corpus/succinct_elias_fano/extreme-keys").as_slice(),
        include_bytes!("../corpus/succinct_elias_fano/word-seams").as_slice(),
    ] {
        check(data);
    }
    check_keys(&[u64::MAX, 0, u64::MAX]);
    check_bits(513, [0, 63, 64, 511, 512, 513]);
    check_bits(0, [0]);
}
