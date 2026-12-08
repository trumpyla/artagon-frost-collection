//! Answer-checked Patricia build and lookup benchmarks. The synthetic matrix
//! nests host routes inside disjoint /30 blocks. The BGP fixtures exercise
//! deeper compressed edges in IPv4 and IPv6.
#![forbid(unsafe_code)]

use core::{
    hint::black_box,
    net::{Ipv4Addr, Ipv6Addr},
};
use frost_interval::lpm::{BitPrefix, FrozenLpmMap, Ipv4Net, Ipv6Net};
use frost_test_support::{
    bench as support,
    bench_workloads::{
        BenchFilter, BenchPayload, BenchWorkloadError, ColdCacheGate, ColdEvictor, Payload64B,
        Payload256B,
    },
    exotic_workloads::{
        ipv4_bgp_10k_overlapping, ipv6_bgp_2k_overlapping, oracle_lpm_ipv4, oracle_lpm_ipv6,
    },
};

const SIZES: [usize; 6] = [0, 64, 1_024, 16_384, 262_144, 1_048_576];
const RATES: [usize; 5] = [0, 10, 50, 90, 100];
const BATCH: usize = 100;

struct Queries {
    addrs: [Ipv4Addr; BATCH],
    ranks: [Option<usize>; BATCH],
}

fn rows(n: usize, rate: usize) -> Result<Queries, BenchWorkloadError> {
    if n == 0 && rate != 0 {
        return Err(BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: rate });
    }
    let mut addrs = [Ipv4Addr::UNSPECIFIED; BATCH];
    let mut ranks = [None; BATCH];
    for (i, (addr, rank)) in addrs.iter_mut().zip(&mut ranks).enumerate() {
        // A coprime stride mixes hits and misses while preserving exact counts.
        let j = i * 37 % BATCH;
        let bits = if j < rate {
            let k = (j * 70_501 + i * 17) % n;
            *rank = Some(k);
            let base = u32::try_from(k / 2 * 4).unwrap();
            // The host route uses offset 1. The parent is queried at
            // offset 2, even when a host route also exists.
            base + if k.is_multiple_of(2) { 2 } else { 1 }
        } else {
            0x8000_0000 + u32::try_from(j).unwrap()
        };
        *addr = Ipv4Addr::from_bits(bits);
    }
    Ok(Queries { addrs, ranks })
}

fn key(rank: usize) -> Ipv4Net {
    let base = u32::try_from(rank / 2 * 4).unwrap();
    let (bits, len) = if rank.is_multiple_of(2) {
        (base, 30)
    } else {
        (base + 1, 32)
    };
    Ipv4Net::new(Ipv4Addr::from_bits(bits), len).unwrap()
}

fn digest<P: BitPrefix, V: BenchPayload>(value: Option<(&P, &V)>) -> u64 {
    value.map_or(0, |(prefix, value)| {
        value
            .checksum()
            .wrapping_add(u64::from(prefix.prefix_len()))
    })
}

fn checksum<P: BitPrefix, V: BenchPayload>(map: &FrozenLpmMap<P, V>, addrs: &[P::Addr]) -> u64 {
    black_box(addrs).iter().fold(0_u64, |sum, addr| {
        sum.wrapping_add(digest(map.longest_match(black_box(addr))))
    })
}

fn run_matrix<V: BenchPayload>(
    filter: &BenchFilter,
    gate: ColdCacheGate,
    evictor: &mut Option<ColdEvictor>,
) {
    for n in SIZES {
        let stem = format!("lpm.ipv4_nested.{}.n{n}.patricia", V::TAG);
        let build_name = format!("{stem}.build");
        let wanted = RATES.iter().any(|rate| {
            filter.matches(&format!("{stem}.hit_{rate}.get"))
                || filter.matches(&format!("{stem}.hit_{rate}.cold_get"))
        });
        if !wanted && !filter.matches(&build_name) {
            continue;
        }
        let input = || {
            (0..n)
                .rev()
                .map(|rank| (key(rank), V::from_rank(rank)))
                .collect()
        };
        if filter.matches(&build_name) {
            support::measure_with_setup(&build_name, support::as_u64(n), input, |rules| {
                support::as_u64(
                    black_box(FrozenLpmMap::try_from_entries(core::mem::take(rules)).unwrap())
                        .len(),
                )
            });
        }
        if !wanted {
            continue;
        }
        let map = FrozenLpmMap::try_from_entries(input()).unwrap();
        for rate in RATES {
            let batch = match rows(n, rate) {
                Ok(batch) => batch,
                Err(error) => {
                    assert_eq!(
                        error,
                        BenchWorkloadError::PositiveHitRateOnEmptySet { hit_pct: rate }
                    );
                    continue;
                }
            };
            let name = format!("{stem}.hit_{rate}");
            let warm_name = format!("{name}.get");
            let cold_name = format!("{name}.cold_get");
            if !filter.matches(&warm_name) && !filter.matches(&cold_name) {
                continue;
            }
            let expected = verify_batch(&map, &batch, rate);
            if filter.matches(&warm_name) {
                support::measure(&warm_name, expected, || checksum(&map, &batch.addrs));
            }
            if filter.matches(&cold_name) {
                match gate {
                    ColdCacheGate::ListOnly => {
                        assert_eq!(checksum(&map, &batch.addrs), expected);
                        let _ = support::list_case(&cold_name, "destructive-with-setup");
                    }
                    ColdCacheGate::Admitted { .. } => support::measure_with_setup(
                        &cold_name,
                        expected,
                        || evictor.as_mut().expect("validated LLC buffer").evict(),
                        |_| checksum(&map, &batch.addrs),
                    ),
                    ColdCacheGate::SkippedWarm => {}
                }
            }
        }
    }
}

fn verify_batch<V: BenchPayload>(
    map: &FrozenLpmMap<Ipv4Net, V>,
    batch: &Queries,
    rate: usize,
) -> u64 {
    let mut hits = 0;
    let mut expected = 0_u64;
    for (addr, rank) in batch.addrs.iter().zip(batch.ranks) {
        let observed = map.longest_match(addr);
        let wanted = rank.map(|rank| (key(rank), V::from_rank(rank)));
        assert_eq!(observed, wanted.as_ref().map(|(p, v)| (p, v)));
        expected = expected.wrapping_add(digest(wanted.as_ref().map(|(p, v)| (p, v))));
        hits += usize::from(observed.is_some());
    }
    assert_eq!(hits, rate);
    expected
}

fn run_bgp(filter: &BenchFilter) {
    let name = "lpm.ipv4_bgp.4b.n10000.patricia.get";
    if filter.matches(name) {
        let data = ipv4_bgp_10k_overlapping();
        let map = FrozenLpmMap::try_from_entries(
            data.rules
                .iter()
                .map(|&((net, len), v)| (Ipv4Net::new(Ipv4Addr::from_bits(net), len).unwrap(), v))
                .collect(),
        )
        .unwrap();
        let addrs: Vec<_> = data
            .probe_addrs
            .iter()
            .copied()
            .map(Ipv4Addr::from_bits)
            .collect();
        let expected = addrs.iter().fold(0_u64, |sum, addr| {
            let actual = map.longest_match(addr);
            let wanted = oracle_lpm_ipv4(&data.rules, addr.to_bits());
            assert_eq!(
                actual.map(|(p, v)| ((p.network().to_bits(), p.prefix_len()), *v)),
                wanted
            );
            sum.wrapping_add(wanted.map_or(0, |((_, len), v)| v.checksum() + u64::from(len)))
        });
        support::measure(name, expected, || checksum(&map, &addrs));
    }

    let name = "lpm.ipv6_bgp.4b.n2000.patricia.get";
    if filter.matches(name) {
        let data = ipv6_bgp_2k_overlapping();
        let map = FrozenLpmMap::try_from_entries(
            data.rules
                .iter()
                .map(|&((net, len), v)| (Ipv6Net::new(Ipv6Addr::from_bits(net), len).unwrap(), v))
                .collect(),
        )
        .unwrap();
        let addrs: Vec<_> = data
            .probe_addrs
            .iter()
            .copied()
            .map(Ipv6Addr::from_bits)
            .collect();
        let expected = addrs.iter().fold(0_u64, |sum, addr| {
            let actual = map.longest_match(addr);
            let wanted = oracle_lpm_ipv6(&data.rules, addr.to_bits());
            assert_eq!(
                actual.map(|(p, v)| ((p.network().to_bits(), p.prefix_len()), *v)),
                wanted
            );
            sum.wrapping_add(wanted.map_or(0, |((_, len), v)| v.checksum() + u64::from(len)))
        });
        support::measure(name, expected, || checksum(&map, &addrs));
    }
}

fn main() {
    if !support::listing() {
        support::header();
    }
    let filter = BenchFilter::from_env();
    let gate = ColdCacheGate::from_env("exotic_lpm", &filter);
    let mut evictor = match gate {
        ColdCacheGate::Admitted { llc_bytes } => Some(ColdEvictor::new(llc_bytes)),
        ColdCacheGate::ListOnly | ColdCacheGate::SkippedWarm => None,
    };
    run_matrix::<()>(&filter, gate, &mut evictor);
    run_matrix::<u32>(&filter, gate, &mut evictor);
    run_matrix::<Payload64B>(&filter, gate, &mut evictor);
    run_matrix::<Payload256B>(&filter, gate, &mut evictor);
    run_bgp(&filter);
}
