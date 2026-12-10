//! Benchmark suite for `FrozenPrefixSet` and `FrozenPrefixMap` (`T52`).
//!
//! Compares the prefix trie against `std::collections::BTreeSet<String>` and
//! `BTreeMap<String, u32>` controls on hierarchical URN corpora:
//! - `hierarchical_urn_8k` (`n = 8,192`) and generated URN corpora of sizes
//!   `N in {0, 64, 1_024, 16_384}`;
//! - exact hit rates `0%`, `50%` and `100%` for `contains`; `N = 0` runs the
//!   `0%` hit rate only, and preflight rejects a positive hit rate on an
//!   empty corpus;
//! - batch `contains`, `prefix_count`, `longest_prefix`, map
//!   `values_with_prefix`, and `build` from shuffled keys.
//!
//! Every candidate and control answer is checked against an independent
//! `BTreeSet` oracle outside the timed region; `support::measure` checks the
//! kernel's answer once more before timing. `build` times construction and
//! the drop of the built value; input cloning is setup and is not timed.
//! `FROST_BENCH_LIST=1` lists every case and skips timing.
#![forbid(unsafe_code)]

use frost_test_support::bench as support;
use frost_test_support::bench_workloads::BenchFilter;
use frost_test_support::exotic_workloads::{
    PrefixStringCorpus, hierarchical_urn_8k, hierarchical_urn_corpus,
};
use frost_trie::{FrozenPrefixMap, FrozenPrefixSet};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::ops::Bound;

const SEED: u64 = 0x5052_4546_4958_0052;
const SIZES: [usize; 4] = [0, 64, 1024, 16_384];
const HITS: [usize; 3] = [0, 50, 100];
const BATCH_LEN: usize = 1000;

/// A query batch with an exact share of present keys.
#[derive(Debug)]
struct HitBatch {
    queries: Vec<String>,
    hits: u64,
}

/// Builds `BATCH_LEN` queries of which exactly `hit_percent`% are present.
///
/// # Errors
/// Refuses a positive hit rate on an empty corpus.
fn hit_batch(corpus: &[String], hit_percent: usize) -> Result<HitBatch, String> {
    if corpus.is_empty() && hit_percent > 0 {
        return Err(format!(
            "hit rate {hit_percent}% requested on an empty corpus"
        ));
    }
    let present = BATCH_LEN * hit_percent / 100;
    let mut queries = Vec::with_capacity(BATCH_LEN);
    for i in 0..BATCH_LEN {
        if i < present {
            queries.push(corpus[(i * 7919) % corpus.len()].clone());
        } else {
            queries.push(format!("urn:frost:absent:{i:05}"));
        }
    }
    Ok(HitBatch {
        queries,
        hits: support::as_u64(present),
    })
}

fn preflight() {
    assert!(
        hit_batch(&[], 10).is_err(),
        "positive hit rate on an empty corpus must be refused"
    );
    assert_eq!(hit_batch(&[], 0).expect("0% on empty").hits, 0);
    let one = ["urn:x".to_owned()];
    assert_eq!(hit_batch(&one, 50).expect("50%").hits, 500);
}

fn corpus(n: usize) -> PrefixStringCorpus {
    if n == 0 {
        PrefixStringCorpus {
            keys: Vec::new(),
            shuffled_keys: Vec::new(),
            present_queries: Vec::new(),
            absent_queries: Vec::new(),
            prefix_probes: Vec::new(),
            ancestor_probes: Vec::new(),
        }
    } else {
        hierarchical_urn_corpus(n, SEED)
    }
}

/// Prefixes probed by `prefix_count` and `values_with_prefix`: every
/// distinct colon-terminated namespace of the first keys, and the empty
/// prefix.
fn prefix_batch(keys: &[String]) -> Vec<String> {
    let mut prefixes = BTreeSet::from([String::new(), "urn:frost:absent:".to_owned()]);
    for key in keys.iter().step_by((keys.len() / 64).max(1)) {
        for (cut, _) in key.match_indices(':') {
            prefixes.insert(key[..=cut].to_owned());
        }
    }
    prefixes.into_iter().collect()
}

/// Queries for `longest_prefix`: stored keys extended past a separator.
fn ancestor_batch(keys: &[String]) -> Vec<String> {
    let mut queries: Vec<String> = keys
        .iter()
        .step_by((keys.len() / 256).max(1))
        .map(|key| format!("{key}:child-probe"))
        .collect();
    queries.push("zzz:unmatched".to_owned());
    queries
}

fn oracle_count(keys: &BTreeSet<String>, prefix: &str) -> usize {
    keys.iter().filter(|k| k.starts_with(prefix)).count()
}

fn oracle_longest(keys: &BTreeSet<String>, query: &str) -> usize {
    keys.iter()
        .filter(|k| query.starts_with(k.as_str()))
        .map(String::len)
        .max()
        .map_or(0, |len| len + 1)
}

fn btree_count(keys: &BTreeSet<String>, prefix: &str) -> usize {
    keys.range::<str, _>((Bound::Included(prefix), Bound::Unbounded))
        .take_while(|k| k.starts_with(prefix))
        .count()
}

fn btree_longest(keys: &BTreeSet<String>, query: &str) -> usize {
    query
        .char_indices()
        .map(|(cut, _)| cut)
        .chain([query.len()])
        .filter(|&cut| keys.contains(&query[..cut]))
        .max()
        .map_or(0, |len| len + 1)
}

fn run_dataset(filter: &BenchFilter, dataset: &str, corpus: &PrefixStringCorpus, hits: &[usize]) {
    let keys = &corpus.keys;
    let oracle: BTreeSet<String> = keys.iter().cloned().collect();
    let set = FrozenPrefixSet::try_from_sorted_unique(keys.clone()).expect("sorted unique corpus");
    let map: FrozenPrefixMap<String, u32> = keys.iter().cloned().zip(0..).collect();
    let control_map: BTreeMap<String, u32> = keys.iter().cloned().zip(0..).collect();
    let run = |name: String, expected: u64, kernel: &mut dyn FnMut() -> u64| {
        if filter.matches(&name) {
            support::measure(&name, expected, kernel);
        }
    };

    run_contains(&run, dataset, keys, &oracle, &set, hits);
    run_prefix_queries(&run, dataset, keys, &oracle, &set, &map, &control_map);
    run_build(filter, dataset, corpus);
}

type Run<'a> = dyn Fn(String, u64, &mut dyn FnMut() -> u64) + 'a;

/// Exact-hit-rate `contains` batches against the `BTreeSet` control.
fn run_contains(
    run: &Run<'_>,
    dataset: &str,
    keys: &[String],
    oracle: &BTreeSet<String>,
    set: &FrozenPrefixSet<String>,
    hits: &[usize],
) {
    for &hit in hits {
        let batch = hit_batch(keys, hit).expect("admitted hit rate");
        let oracle_hits = batch.queries.iter().filter(|q| oracle.contains(*q)).count();
        assert_eq!(support::as_u64(oracle_hits), batch.hits);
        run(
            format!("prefix.{dataset}.hit_{hit}.frozen_prefix_set.contains"),
            batch.hits,
            &mut || {
                let count = batch
                    .queries
                    .iter()
                    .filter(|q| set.contains(q.as_str()))
                    .count();
                support::as_u64(black_box(count))
            },
        );
        run(
            format!("prefix.{dataset}.hit_{hit}.btree_set.contains"),
            batch.hits,
            &mut || {
                let count = batch.queries.iter().filter(|q| oracle.contains(*q)).count();
                support::as_u64(black_box(count))
            },
        );
    }
}

/// `prefix_count`, `values_with_prefix` and `longest_prefix` batches.
fn run_prefix_queries(
    run: &Run<'_>,
    dataset: &str,
    keys: &[String],
    oracle: &BTreeSet<String>,
    set: &FrozenPrefixSet<String>,
    map: &FrozenPrefixMap<String, u32>,
    control_map: &BTreeMap<String, u32>,
) {
    let prefixes = prefix_batch(keys);
    let expected_count: u64 = prefixes
        .iter()
        .map(|p| support::as_u64(oracle_count(oracle, p)))
        .sum();
    run(
        format!("prefix.{dataset}.frozen_prefix_set.prefix_count"),
        expected_count,
        &mut || {
            prefixes
                .iter()
                .map(|p| support::as_u64(set.prefix_count(p.as_str())))
                .sum()
        },
    );
    run(
        format!("prefix.{dataset}.btree_set.prefix_count"),
        expected_count,
        &mut || {
            prefixes
                .iter()
                .map(|p| support::as_u64(btree_count(oracle, p)))
                .sum()
        },
    );
    run(
        format!("prefix.{dataset}.frozen_prefix_map.values_with_prefix"),
        expected_count,
        &mut || {
            prefixes
                .iter()
                .map(|p| support::as_u64(map.values_with_prefix(p.as_str()).len()))
                .sum()
        },
    );
    run(
        format!("prefix.{dataset}.btree_map.values_with_prefix"),
        expected_count,
        &mut || {
            prefixes
                .iter()
                .map(|p| {
                    let values = control_map
                        .range::<str, _>((Bound::Included(p.as_str()), Bound::Unbounded))
                        .take_while(|(k, _)| k.starts_with(p.as_str()))
                        .map(|(_, v)| v);
                    support::as_u64(values.count())
                })
                .sum()
        },
    );

    let ancestors = ancestor_batch(keys);
    let expected_longest: u64 = ancestors
        .iter()
        .map(|q| support::as_u64(oracle_longest(oracle, q)))
        .sum();
    run(
        format!("prefix.{dataset}.frozen_prefix_set.longest_prefix"),
        expected_longest,
        &mut || {
            ancestors
                .iter()
                .map(|q| support::as_u64(set.longest_prefix(q.as_str()).map_or(0, |p| p.len() + 1)))
                .sum()
        },
    );
    run(
        format!("prefix.{dataset}.btree_set.longest_prefix"),
        expected_longest,
        &mut || {
            ancestors
                .iter()
                .map(|q| support::as_u64(btree_longest(oracle, q)))
                .sum()
        },
    );
}

/// Construction from shuffled keys; cloning the input is untimed setup, and
/// the drop of the built value is timed.
fn run_build(filter: &BenchFilter, dataset: &str, corpus: &PrefixStringCorpus) {
    let keys = &corpus.keys;
    let build_name = format!("prefix.{dataset}.frozen_prefix_set.build");
    if filter.matches(&build_name) {
        support::measure_with_setup(
            &build_name,
            support::as_u64(keys.len()),
            || corpus.shuffled_keys.clone(),
            |input| {
                let built: FrozenPrefixSet<String> = std::mem::take(input).into_iter().collect();
                support::as_u64(built.len())
            },
        );
    }
    let control_name = format!("prefix.{dataset}.btree_set.build");
    if filter.matches(&control_name) {
        support::measure_with_setup(
            &control_name,
            support::as_u64(keys.len()),
            || corpus.shuffled_keys.clone(),
            |input| {
                let built: BTreeSet<String> = std::mem::take(input).into_iter().collect();
                support::as_u64(built.len())
            },
        );
    }
}

fn main() {
    preflight();
    let filter = BenchFilter::from_env();
    if !support::listing() {
        support::header();
    }
    run_dataset(&filter, "urn8k", &hierarchical_urn_8k(), &HITS);
    for n in SIZES {
        let hits: &[usize] = if n == 0 { &[0] } else { &HITS };
        run_dataset(&filter, &format!("urn.n{n}"), &corpus(n), hits);
    }
    support::finish();
}
