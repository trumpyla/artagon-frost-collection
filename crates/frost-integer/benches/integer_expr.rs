//! Benchmarks comparing fused borrowed [`IntSetExpr`] cursor, windowed, and
//! count execution against eager materializing [`FrozenIntSet`] intermediates
//! and `std::collections::BTreeSet` controls (`frost-6am.5`, `ADR-0023`).
//!
//! Run `cargo bench --locked -p frost-integer --features int-set --bench integer_expr`.
//!
//! Timing boundary: input collections (`FrozenIntSet` and `BTreeSet` operands)
//! are constructed once outside the timed region. Each measured kernel times
//! expression composition plus query execution (or eager intermediate
//! materialization and drop for `eager` / `btree_set` controls). Every case
//! verifies its exact answer against the `BTreeSet` oracle before timing.
#![forbid(unsafe_code)]

use frost_integer::integer::{FrozenIntSet, IntSetPolicy};
use frost_test_support::bench as support;
use std::collections::BTreeSet;
use std::hint::black_box;

const SIZES: [usize; 2] = [4_096, 65_536];

fn mix(digest: u64, value: u64) -> u64 {
    (digest ^ value).wrapping_mul(0x0000_0100_0000_01B3)
}

fn digest_u32(iter: impl IntoIterator<Item = u32>) -> u64 {
    iter.into_iter()
        .fold(0xCBF2_9CE4_8422_2325, |acc, v| mix(acc, u64::from(v)))
}

fn digest_u64(iter: impl IntoIterator<Item = u64>) -> u64 {
    iter.into_iter().fold(0xCBF2_9CE4_8422_2325, mix)
}

#[allow(clippy::too_many_lines)]
fn bench_dense_three_way(size: usize) {
    let span = u32::try_from(size * 2).expect("dense span fits u32");
    let left_vals: Vec<u32> = (0..span).filter(|x| x % 2 == 0).collect();
    let mid_vals: Vec<u32> = (0..span).filter(|x| x % 3 != 0).collect();
    let exclude_vals: Vec<u32> = (0..span).filter(|x| x % 5 == 0).collect();

    let set_left =
        FrozenIntSet::try_from_iter(left_vals.iter().copied(), IntSetPolicy::dense()).unwrap();
    let set_mid =
        FrozenIntSet::try_from_iter(mid_vals.iter().copied(), IntSetPolicy::dense()).unwrap();
    let set_excl =
        FrozenIntSet::try_from_iter(exclude_vals.iter().copied(), IntSetPolicy::dense()).unwrap();

    let tree_left: BTreeSet<u32> = left_vals.into_iter().collect();
    let tree_mid: BTreeSet<u32> = mid_vals.into_iter().collect();
    let tree_excl: BTreeSet<u32> = exclude_vals.into_iter().collect();

    let expected_vec: Vec<u32> = tree_left
        .intersection(&tree_mid)
        .copied()
        .filter(|x| !tree_excl.contains(x))
        .collect();
    let expected_count = support::as_u64(expected_vec.len());
    let expected_first = u64::from(expected_vec[0]);
    let expected_win = digest_u32(expected_vec.iter().copied().skip(100).take(20));

    let prefix = format!("int_expr.dense_three_way.n{size}");

    support::measure(&format!("{prefix}.expr.count_wide"), expected_count, || {
        u64::try_from(
            black_box(&set_left)
                .view()
                .and(black_box(&set_mid))
                .and_not(black_box(&set_excl))
                .count_wide(),
        )
        .expect("count fits u64")
    });
    support::measure(
        &format!("{prefix}.eager.count_wide"),
        expected_count,
        || {
            let inter = black_box(&set_left).intersection(black_box(&set_mid));
            inter.difference_len(black_box(&set_excl))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.count_wide"),
        expected_count,
        || {
            let count = black_box(&tree_left)
                .intersection(black_box(&tree_mid))
                .filter(|x| !black_box(&tree_excl).contains(x))
                .count();
            support::as_u64(count)
        },
    );

    support::measure(&format!("{prefix}.expr.first"), expected_first, || {
        u64::from(
            black_box(&set_left)
                .view()
                .and(black_box(&set_mid))
                .and_not(black_box(&set_excl))
                .first()
                .expect("non-empty"),
        )
    });
    support::measure(&format!("{prefix}.eager.first"), expected_first, || {
        let res = black_box(&set_left)
            .intersection(black_box(&set_mid))
            .difference(black_box(&set_excl));
        u64::from(res.iter().next().expect("non-empty"))
    });
    support::measure(&format!("{prefix}.btree_set.first"), expected_first, || {
        u64::from(
            *black_box(&tree_left)
                .intersection(black_box(&tree_mid))
                .find(|x| !black_box(&tree_excl).contains(x))
                .expect("non-empty"),
        )
    });

    support::measure(
        &format!("{prefix}.expr.window_take20"),
        expected_win,
        || {
            digest_u32(
                black_box(&set_left)
                    .view()
                    .and(black_box(&set_mid))
                    .and_not(black_box(&set_excl))
                    .iter_window(100, 20),
            )
        },
    );
    support::measure(
        &format!("{prefix}.eager.window_take20"),
        expected_win,
        || {
            let res = black_box(&set_left)
                .intersection(black_box(&set_mid))
                .difference(black_box(&set_excl));
            digest_u32(res.iter().skip(100).take(20))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.window_take20"),
        expected_win,
        || {
            digest_u32(
                black_box(&tree_left)
                    .intersection(black_box(&tree_mid))
                    .copied()
                    .filter(|x| !black_box(&tree_excl).contains(x))
                    .skip(100)
                    .take(20),
            )
        },
    );

    support::measure(
        &format!("{prefix}.expr.materialize"),
        expected_count,
        || {
            let res = black_box(&set_left)
                .view()
                .and(black_box(&set_mid))
                .and_not(black_box(&set_excl))
                .materialize(IntSetPolicy::auto())
                .expect("auto materialize");
            black_box(res).cardinality()
        },
    );
    support::measure(
        &format!("{prefix}.eager.materialize"),
        expected_count,
        || {
            let res = black_box(&set_left)
                .intersection(black_box(&set_mid))
                .difference(black_box(&set_excl));
            black_box(res).cardinality()
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.materialize"),
        expected_count,
        || {
            let res: BTreeSet<u32> = black_box(&tree_left)
                .intersection(black_box(&tree_mid))
                .copied()
                .filter(|x| !black_box(&tree_excl).contains(x))
                .collect();
            support::as_u64(black_box(res).len())
        },
    );
}

#[allow(clippy::too_many_lines)]
fn bench_skewed_and(size: usize) {
    let span = u32::try_from(size * 4).expect("skew span fits u32");
    let step = (span / 64).max(1);
    let small_vals: Vec<u32> = (0..64).map(|i| i * step).collect();
    let even_vals: Vec<u32> = (0..span).filter(|x| x % 2 == 0).collect();
    let quad_vals: Vec<u32> = (0..span).filter(|x| x % 4 == 0).collect();

    let small =
        FrozenIntSet::try_from_iter(small_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let large_even =
        FrozenIntSet::try_from_iter(even_vals.iter().copied(), IntSetPolicy::roaring()).unwrap();
    let large_quad =
        FrozenIntSet::try_from_iter(quad_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();

    let tree_small: BTreeSet<u32> = small_vals.into_iter().collect();
    let tree_even: BTreeSet<u32> = even_vals.into_iter().collect();
    let tree_quad: BTreeSet<u32> = quad_vals.into_iter().collect();

    let expected_vec: Vec<u32> = tree_small
        .iter()
        .copied()
        .filter(|x| tree_even.contains(x) && tree_quad.contains(x))
        .collect();
    let expected_count = support::as_u64(expected_vec.len());
    let expected_first = u64::from(expected_vec[0]);
    let expected_win = digest_u32(expected_vec.iter().copied().take(20));

    let prefix = format!("int_expr.skewed_and.n{size}");

    support::measure(&format!("{prefix}.expr.count_wide"), expected_count, || {
        u64::try_from(
            black_box(&large_even)
                .view()
                .and(black_box(&large_quad))
                .and(black_box(&small))
                .count_wide(),
        )
        .expect("count fits u64")
    });
    support::measure(
        &format!("{prefix}.eager.count_wide"),
        expected_count,
        || {
            let inter = black_box(&large_even).intersection(black_box(&large_quad));
            inter.intersection_len(black_box(&small))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.count_wide"),
        expected_count,
        || {
            let inter: BTreeSet<u32> = black_box(&tree_even)
                .intersection(black_box(&tree_quad))
                .copied()
                .collect();
            support::as_u64(inter.intersection(black_box(&tree_small)).count())
        },
    );

    support::measure(&format!("{prefix}.expr.first"), expected_first, || {
        u64::from(
            black_box(&large_even)
                .view()
                .and(black_box(&large_quad))
                .and(black_box(&small))
                .first()
                .expect("non-empty"),
        )
    });
    support::measure(&format!("{prefix}.eager.first"), expected_first, || {
        let res = black_box(&large_even)
            .intersection(black_box(&large_quad))
            .intersection(black_box(&small));
        u64::from(res.iter().next().expect("non-empty"))
    });
    support::measure(&format!("{prefix}.btree_set.first"), expected_first, || {
        u64::from(
            *black_box(&tree_small)
                .iter()
                .find(|x| black_box(&tree_even).contains(x) && black_box(&tree_quad).contains(x))
                .expect("non-empty"),
        )
    });

    support::measure(
        &format!("{prefix}.expr.window_take20"),
        expected_win,
        || {
            digest_u32(
                black_box(&large_even)
                    .view()
                    .and(black_box(&large_quad))
                    .and(black_box(&small))
                    .iter_window(0, 20),
            )
        },
    );
    support::measure(
        &format!("{prefix}.eager.window_take20"),
        expected_win,
        || {
            let res = black_box(&large_even)
                .intersection(black_box(&large_quad))
                .intersection(black_box(&small));
            digest_u32(res.iter().take(20))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.window_take20"),
        expected_win,
        || {
            digest_u32(
                black_box(&tree_small)
                    .iter()
                    .copied()
                    .filter(|x| {
                        black_box(&tree_even).contains(x) && black_box(&tree_quad).contains(x)
                    })
                    .take(20),
            )
        },
    );
}

#[allow(clippy::too_many_lines)]
fn bench_clustered_mixed(size: usize) {
    let chunks = 4_u64;
    let per_chunk = (size as u64) / chunks;
    let mut left_vals = Vec::with_capacity(size);
    let mut right_vals = Vec::with_capacity(size);
    let mut filter_vals = Vec::with_capacity(size);
    let mut excl_vals = Vec::with_capacity(size);
    for ch in 0..chunks {
        let base = ch << 16;
        for idx in 0..per_chunk {
            left_vals.push(base + idx * 2);
            right_vals.push(base + idx * 2 + 1);
            if idx % 3 != 0 {
                filter_vals.push(base + idx * 2);
                filter_vals.push(base + idx * 2 + 1);
            }
            if idx % 5 == 0 {
                excl_vals.push(base + idx * 2);
            }
        }
    }

    let set_left =
        FrozenIntSet::try_from_iter(left_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let set_right =
        FrozenIntSet::try_from_iter(right_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let set_filter =
        FrozenIntSet::try_from_iter(filter_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();
    let set_excl =
        FrozenIntSet::try_from_iter(excl_vals.iter().copied(), IntSetPolicy::chunked()).unwrap();

    let tree_left: BTreeSet<u64> = left_vals.into_iter().collect();
    let tree_right: BTreeSet<u64> = right_vals.into_iter().collect();
    let tree_filter: BTreeSet<u64> = filter_vals.into_iter().collect();
    let tree_excl: BTreeSet<u64> = excl_vals.into_iter().collect();

    let expected_vec: Vec<u64> = tree_left
        .union(&tree_right)
        .copied()
        .filter(|x| tree_filter.contains(x) && !tree_excl.contains(x))
        .collect();
    let expected_count = support::as_u64(expected_vec.len());
    let range_lo = 2_u64 << 16;
    let range_hi = (2_u64 << 16) + per_chunk;
    let expected_rwin = digest_u64(
        expected_vec
            .iter()
            .copied()
            .filter(|&x| (range_lo..=range_hi).contains(&x))
            .skip(10)
            .take(20),
    );

    let prefix = format!("int_expr.clustered_mixed.n{size}");

    support::measure(&format!("{prefix}.expr.count_wide"), expected_count, || {
        u64::try_from(
            black_box(&set_left)
                .view()
                .or(black_box(&set_right))
                .and(black_box(&set_filter).view().and_not(black_box(&set_excl)))
                .count_wide(),
        )
        .expect("count fits u64")
    });
    support::measure(
        &format!("{prefix}.eager.count_wide"),
        expected_count,
        || {
            let union_lr = black_box(&set_left).union(black_box(&set_right));
            let diff_fe = black_box(&set_filter).difference(black_box(&set_excl));
            union_lr.intersection_len(&diff_fe)
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.count_wide"),
        expected_count,
        || {
            let count = black_box(&tree_left)
                .union(black_box(&tree_right))
                .filter(|x| {
                    black_box(&tree_filter).contains(x) && !black_box(&tree_excl).contains(x)
                })
                .count();
            support::as_u64(count)
        },
    );

    support::measure(
        &format!("{prefix}.expr.range_window"),
        expected_rwin,
        || {
            digest_u64(
                black_box(&set_left)
                    .view()
                    .or(black_box(&set_right))
                    .and(black_box(&set_filter).view().and_not(black_box(&set_excl)))
                    .iter_range_window(range_lo..=range_hi, 10, 20),
            )
        },
    );
    support::measure(
        &format!("{prefix}.eager.range_window"),
        expected_rwin,
        || {
            let union_lr = black_box(&set_left).union(black_box(&set_right));
            let diff_fe = black_box(&set_filter).difference(black_box(&set_excl));
            let res = union_lr.intersection(&diff_fe);
            digest_u64(
                res.iter()
                    .filter(|&x| (range_lo..=range_hi).contains(&x))
                    .skip(10)
                    .take(20),
            )
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.range_window"),
        expected_rwin,
        || {
            digest_u64(
                black_box(&tree_left)
                    .range(range_lo..=range_hi)
                    .chain(black_box(&tree_right).range(range_lo..=range_hi))
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .filter(|x| {
                        black_box(&tree_filter).contains(x) && !black_box(&tree_excl).contains(x)
                    })
                    .skip(10)
                    .take(20),
            )
        },
    );

    support::measure(
        &format!("{prefix}.expr.materialize"),
        expected_count,
        || {
            let res = black_box(&set_left)
                .view()
                .or(black_box(&set_right))
                .and(black_box(&set_filter).view().and_not(black_box(&set_excl)))
                .materialize(IntSetPolicy::chunked())
                .expect("chunked materialize");
            black_box(res).cardinality()
        },
    );
    support::measure(
        &format!("{prefix}.eager.materialize"),
        expected_count,
        || {
            let union_lr = black_box(&set_left).union(black_box(&set_right));
            let diff_fe = black_box(&set_filter).difference(black_box(&set_excl));
            black_box(union_lr.intersection(&diff_fe)).cardinality()
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.materialize"),
        expected_count,
        || {
            let res: BTreeSet<u64> = black_box(&tree_left)
                .union(black_box(&tree_right))
                .copied()
                .filter(|x| {
                    black_box(&tree_filter).contains(x) && !black_box(&tree_excl).contains(x)
                })
                .collect();
            support::as_u64(black_box(res).len())
        },
    );
}

#[allow(clippy::too_many_lines)]
fn bench_sparse_leapfrog(size: usize) {
    let first_vals: Vec<u64> = (0..size as u64).map(|i| i * 197 + 3).collect();
    let second_vals: Vec<u64> = (0..size as u64).map(|i| i * 394 + 3).collect();
    let third_vals: Vec<u64> = (0..size as u64).map(|i| i * 591 + 3).collect();

    let set_first =
        FrozenIntSet::try_from_iter(first_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let set_second =
        FrozenIntSet::try_from_iter(second_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();
    let set_third =
        FrozenIntSet::try_from_iter(third_vals.iter().copied(), IntSetPolicy::sorted()).unwrap();

    let tree_first: BTreeSet<u64> = first_vals.into_iter().collect();
    let tree_second: BTreeSet<u64> = second_vals.into_iter().collect();
    let tree_third: BTreeSet<u64> = third_vals.into_iter().collect();

    let expected_vec: Vec<u64> = tree_first
        .intersection(&tree_second)
        .copied()
        .filter(|x| tree_third.contains(x))
        .collect();
    let expected_count = support::as_u64(expected_vec.len());
    let expected_first = expected_vec[0];
    let expected_win = digest_u64(expected_vec.iter().copied().skip(10).take(20));

    let prefix = format!("int_expr.sparse_leapfrog.n{size}");

    support::measure(&format!("{prefix}.expr.count_wide"), expected_count, || {
        u64::try_from(
            black_box(&set_first)
                .view()
                .and(black_box(&set_second))
                .and(black_box(&set_third))
                .count_wide(),
        )
        .expect("count fits u64")
    });
    support::measure(
        &format!("{prefix}.eager.count_wide"),
        expected_count,
        || {
            let inter = black_box(&set_first).intersection(black_box(&set_second));
            inter.intersection_len(black_box(&set_third))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.count_wide"),
        expected_count,
        || {
            let count = black_box(&tree_first)
                .intersection(black_box(&tree_second))
                .filter(|x| black_box(&tree_third).contains(x))
                .count();
            support::as_u64(count)
        },
    );

    support::measure(&format!("{prefix}.expr.first"), expected_first, || {
        black_box(&set_first)
            .view()
            .and(black_box(&set_second))
            .and(black_box(&set_third))
            .first()
            .expect("non-empty")
    });
    support::measure(&format!("{prefix}.eager.first"), expected_first, || {
        let res = black_box(&set_first)
            .intersection(black_box(&set_second))
            .intersection(black_box(&set_third));
        res.iter().next().expect("non-empty")
    });
    support::measure(&format!("{prefix}.btree_set.first"), expected_first, || {
        *black_box(&tree_first)
            .intersection(black_box(&tree_second))
            .find(|x| black_box(&tree_third).contains(x))
            .expect("non-empty")
    });

    support::measure(
        &format!("{prefix}.expr.window_take20"),
        expected_win,
        || {
            digest_u64(
                black_box(&set_first)
                    .view()
                    .and(black_box(&set_second))
                    .and(black_box(&set_third))
                    .iter_window(10, 20),
            )
        },
    );
    support::measure(
        &format!("{prefix}.eager.window_take20"),
        expected_win,
        || {
            let res = black_box(&set_first)
                .intersection(black_box(&set_second))
                .intersection(black_box(&set_third));
            digest_u64(res.iter().skip(10).take(20))
        },
    );
    support::measure(
        &format!("{prefix}.btree_set.window_take20"),
        expected_win,
        || {
            digest_u64(
                black_box(&tree_first)
                    .intersection(black_box(&tree_second))
                    .copied()
                    .filter(|x| black_box(&tree_third).contains(x))
                    .skip(10)
                    .take(20),
            )
        },
    );
}

fn main() {
    support::set_bench_crate("frost-integer");
    if !support::listing() {
        support::header();
    }
    let sizes: &[usize] = if support::quick_mode() {
        &SIZES[..1]
    } else {
        &SIZES
    };
    for &n in sizes {
        bench_dense_three_way(n);
        bench_skewed_and(n);
        bench_clustered_mixed(n);
        bench_sparse_leapfrog(n);
    }
    support::finish();
}
