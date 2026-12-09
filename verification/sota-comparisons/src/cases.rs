use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::Write,
    net::Ipv4Addr,
};

use frost::{
    integer::FrozenIntSet,
    lpm::{BitPrefix, FrozenLpmMap, Ipv4Net},
    mphf::FrozenMphfMap,
    prefix::FrozenPrefixSet,
    succinct::FrozenEliasFanoSet,
};
use frost_test_support::exotic_workloads::{
    hierarchical_urn_8k, ipv4_bgp_10k_overlapping, mask_ipv4, monotone_gap16, random_u64_1k,
};

use super::Runner;

#[derive(Clone, Copy)]
enum Family {
    IntSet,
    PrefixSet,
    MphfMap,
    EliasFanoSet,
    LpmMap,
}

#[derive(Clone, Copy)]
pub(super) struct Case {
    name: &'static str,
    family: Family,
    pub(super) cold: bool,
}

impl Case {
    const fn pair(family: Family, warm: &'static str, cold: &'static str) -> [Self; 2] {
        [
            Self {
                name: warm,
                family,
                cold: false,
            },
            Self {
                name: cold,
                family,
                cold: true,
            },
        ]
    }

    pub(super) const fn name(self) -> &'static str {
        self.name
    }

    pub(super) const fn timing(self) -> &'static str {
        if self.cold {
            "destructive-with-setup"
        } else {
            "operation"
        }
    }
}

pub(super) const ALL: [Case; 10] = [
    Case::pair(Family::IntSet, "int_set.warm", "int_set.cold"),
    Case::pair(Family::PrefixSet, "prefix_set.warm", "prefix_set.cold"),
    Case::pair(Family::MphfMap, "mphf_map.warm", "mphf_map.cold"),
    Case::pair(
        Family::EliasFanoSet,
        "elias_fano_set.warm",
        "elias_fano_set.cold",
    ),
    Case::pair(Family::LpmMap, "lpm_map.warm", "lpm_map.cold"),
]
.as_flattened()
.first_chunk::<10>()
.copied()
.unwrap();

fn alternating<T: Clone>(hits: &[T], misses: &[T]) -> Vec<T> {
    hits.iter()
        .zip(misses)
        .take(512)
        .flat_map(|(hit, miss)| [hit.clone(), miss.clone()])
        .collect()
}

pub(super) fn compare(
    runner: &mut Runner<'_, impl Write>,
) -> Result<(), Box<dyn std::error::Error>> {
    match runner.case.family {
        Family::IntSet => {
            let corpus = random_u64_1k();
            let queries = alternating(&corpus.keys, &corpus.absent_queries);
            let exact: HashSet<_> = corpus.keys.iter().copied().collect();
            let frozen: FrozenIntSet<_> = corpus.keys.into_iter().collect();
            runner.compare(
                &queries,
                |query| frozen.contains(query),
                |query| exact.contains(query),
            )
        }
        Family::PrefixSet => {
            let corpus = hierarchical_urn_8k();
            let queries = alternating(&corpus.present_queries, &corpus.absent_queries);
            let exact: BTreeSet<_> = corpus.keys.into_iter().collect();
            let frozen: FrozenPrefixSet<_> = corpus.shuffled_keys.into_iter().collect();
            runner.compare(
                &queries,
                |query| frozen.contains(query.as_str()),
                |query| exact.contains(query.as_str()),
            )
        }
        Family::MphfMap => {
            let corpus = random_u64_1k();
            let queries = alternating(&corpus.keys, &corpus.absent_queries);
            let entries: Vec<_> = corpus
                .keys
                .into_iter()
                .enumerate()
                .map(|(index, key)| (key, index))
                .collect();
            let exact: HashMap<_, _> = entries.iter().copied().collect();
            let frozen = FrozenMphfMap::try_from_unique_entries(entries)?;
            runner.compare(
                &queries,
                |query| frozen.get(query).copied(),
                |query| exact.get(query).copied(),
            )
        }
        Family::EliasFanoSet => {
            let corpus = monotone_gap16();
            let queries = alternating(&corpus.keys, &corpus.absent_queries);
            let frozen = FrozenEliasFanoSet::try_from_iter(corpus.keys.iter().copied())?;
            runner.compare(
                &queries,
                |query| frozen.contains(query),
                |query| corpus.keys.binary_search(query).is_ok(),
            )
        }
        Family::LpmMap => compare_lpm(runner),
    }
}

fn compare_lpm(runner: &mut Runner<'_, impl Write>) -> Result<(), Box<dyn std::error::Error>> {
    let corpus = ipv4_bgp_10k_overlapping();
    let entries = corpus
        .rules_without_default
        .iter()
        .map(|&((network, len), value)| {
            Ipv4Net::new(Ipv4Addr::from(network), len).map(|net| (net, value))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let frozen = FrozenLpmMap::try_from_entries(entries)?;
    let exact: BTreeMap<_, _> = corpus.rules_without_default.into_iter().collect();
    let queries: Vec<_> = corpus.probe_addrs.into_iter().map(Ipv4Addr::from).collect();
    runner.compare(
        &queries,
        |query| {
            frozen
                .longest_match(query)
                .map(|(prefix, value)| ((u32::from(prefix.network()), prefix.prefix_len()), *value))
        },
        |query| {
            let addr = u32::from(*query);
            (0..=32).rev().find_map(|len| {
                let key = (mask_ipv4(addr, len), len);
                exact.get(&key).map(|&value| (key, value))
            })
        },
    )
}
