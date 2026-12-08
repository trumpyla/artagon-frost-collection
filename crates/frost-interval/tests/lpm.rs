//! Canonical prefix, hierarchy, flattening, and value interop contracts.
#![forbid(unsafe_code)]

use core::net::{Ipv4Addr, Ipv6Addr};
use frost_core::{
    SnapshotValue,
    read::{Len, SetContains, ValueRef},
};
use frost_interval::lpm::{
    BatchLpm, BitNet, BitPrefix, FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net, PrefixError,
};
use frost_test_support::exotic_workloads::{
    bitnet4_exhaustive_corpus, ipv4_bgp_10k_overlapping, ipv6_bgp_2k_overlapping, mask_bitnet4,
    oracle_lpm_bitnet4, oracle_lpm_ipv4, oracle_lpm_ipv6,
};
use std::collections::BTreeMap;

type Tiny = BitNet<u8, 4>;

#[test]
fn canonical_prefixes_validate_mask_order_and_format() {
    let ipv4 = Ipv4Addr::new(10, 1, 2, 3);
    let ips = Ipv4Net::new_masked(ipv4, 8).unwrap();
    assert_eq!(Ipv4Net::new(ipv4, 8), Err(PrefixError::HostBits));
    assert_eq!(
        Ipv4Net::new(ipv4, 33),
        Err(PrefixError::InvalidLength { len: 33, width: 32 })
    );
    assert_eq!(ips.to_string(), "10.0.0.0/8");
    assert_eq!(format!("{ips:?}"), "10.0.0.0/8");
    assert!(ips.contains_prefix(&Ipv4Net::new(ipv4, 32).unwrap()));
    assert_eq!(
        ips.address_range(),
        Ipv4Addr::new(10, 0, 0, 0)..=Ipv4Addr::new(10, 255, 255, 255)
    );
    let ipv6 = Ipv6Addr::from_bits(u128::MAX);
    assert_eq!(Ipv6Net::new(ipv6, 127), Err(PrefixError::HostBits));
    assert_eq!(
        Ipv6Net::new(ipv6, 129),
        Err(PrefixError::InvalidLength {
            len: 129,
            width: 128
        })
    );
    assert_eq!(
        Ipv6Net::new_masked(ipv6, 127).unwrap().address_range(),
        Ipv6Addr::from_bits(u128::MAX - 1)..=ipv6
    );
    assert_eq!(
        Ipv6Net::new_masked(ipv6, 0).unwrap().address_range(),
        Ipv6Addr::UNSPECIFIED..=ipv6
    );
    assert_eq!(
        BitNet::<u8, 9>::new(0, 0),
        Err(PrefixError::InvalidWidth {
            width: 9,
            word_width: 8
        })
    );
    assert_eq!(Tiny::new_masked(16, 0), Err(PrefixError::AddressOutOfRange));
    assert_eq!(
        Tiny::new(0, 5),
        Err(PrefixError::InvalidLength { len: 5, width: 4 })
    );
    assert_eq!(BitNet::<u16>::new(65_535, 16).unwrap().network(), 65_535);

    for addr in 0..16 {
        for len in 0..=4 {
            let expected = mask_bitnet4(addr, len);
            let prefix = Tiny::new_masked(addr, len).unwrap();
            assert_eq!(prefix.network(), expected);
            assert_eq!(
                Tiny::new(addr, len),
                if expected == addr {
                    Ok(prefix)
                } else {
                    Err(PrefixError::HostBits)
                }
            );
            assert!(prefix.contains_addr(&addr));
            assert!(!prefix.contains_addr(&16));
        }
    }
}

fn snapshot<T: SnapshotValue>(_: &T) {}

fn key(prefix: Tiny) -> (u8, u8) {
    (prefix.network(), prefix.prefix_len())
}

#[test]
fn bitnet4_all_addresses_and_prefixes_match_independent_oracles() {
    let corpus = bitnet4_exhaustive_corpus();
    assert_eq!(corpus.all_canonical_prefixes.len(), 31);
    assert_eq!(corpus.sample_tables.len(), 64);
    for rules in corpus.sample_tables {
        let entries: Vec<_> = rules
            .iter()
            .map(|&((addr, len), value)| (Tiny::new(addr, len).unwrap(), value))
            .collect();
        let set =
            FrozenLpmSet::try_from_prefixes(entries.iter().map(|&(p, _)| p).collect()).unwrap();
        let map = FrozenLpmMap::try_from_entries(entries).unwrap();
        let unique: BTreeMap<_, _> = rules.iter().copied().collect();
        assert_eq!(Len::len(&map), unique.len());
        assert_eq!(Len::len(&set), unique.len());
        assert!(
            map.entries()
                .map(|(p, v)| (key(*p), *v))
                .eq(unique.iter().map(|(&p, &v)| (p, v)))
        );
        assert!(set.iter().copied().map(key).eq(unique.keys().copied()));

        for addr in 0..16 {
            let expected = oracle_lpm_bitnet4(&rules, addr);
            assert_eq!(
                map.longest_match(&addr).map(|(p, v)| (key(*p), *v)),
                expected
            );
            assert_eq!(
                set.longest_match(&addr).copied().map(key),
                expected.map(|(p, _)| p)
            );
            assert_eq!(set.contains_addr(&addr), expected.is_some());
            let mut ancestors: Vec<_> = unique
                .iter()
                .filter(|&(&(net, len), _)| mask_bitnet4(addr, len) == net)
                .map(|(&p, &v)| (p, v))
                .collect();
            ancestors.sort_by_key(|&((_, len), _)| core::cmp::Reverse(len));
            assert!(
                map.all_matches(&addr)
                    .map(|(p, v)| (key(*p), *v))
                    .eq(ancestors.iter().copied())
            );
            assert!(
                set.all_matches(&addr)
                    .copied()
                    .map(key)
                    .eq(ancestors.iter().map(|&(p, _)| p))
            );
        }

        for &(base, length) in &corpus.all_canonical_prefixes {
            let prefix = Tiny::new(base, length).unwrap();
            let exact = unique.get(&(base, length));
            assert_eq!(ValueRef::get_ref(&map, &prefix), exact);
            assert_eq!(SetContains::contains(&map, &prefix), exact.is_some());
            assert_eq!(SetContains::contains(&set, &prefix), exact.is_some());
            let below: Vec<_> = unique
                .keys()
                .copied()
                .filter(|&(net, len)| len >= length && mask_bitnet4(net, length) == base)
                .collect();
            let mut above: Vec<_> = unique
                .keys()
                .copied()
                .filter(|&(net, len)| len <= length && mask_bitnet4(base, len) == net)
                .collect();
            above.sort_by_key(|&(_, len)| core::cmp::Reverse(len));
            assert!(
                map.subnets(&prefix)
                    .map(|(p, _)| key(*p))
                    .eq(below.iter().copied())
            );
            assert!(set.subnets(&prefix).copied().map(key).eq(below));
            assert!(
                map.supernets(&prefix)
                    .map(|(p, _)| key(*p))
                    .eq(above.iter().copied())
            );
            assert!(set.supernets(&prefix).copied().map(key).eq(above));
        }
        assert!(map.longest_match(&16).is_none());
    }
}

#[test]
fn batch_preflight_preserves_output_and_lookup_order() {
    let addr = Ipv4Addr::new(192, 0, 2, 1);
    let miss = Ipv4Addr::LOCALHOST;
    let prefix = Ipv4Net::new(addr, 32).unwrap();
    let map = FrozenLpmMap::try_from_entries(vec![(prefix, 7)]).unwrap();
    let set = FrozenLpmSet::try_from_prefixes(vec![prefix]).unwrap();
    let duplicate = [addr, miss, addr];
    let mut map_out = [None; 3];
    let mut set_out = [None; 3];
    map.longest_match_batch(&duplicate, &mut map_out);
    set.longest_match_batch(&duplicate, &mut set_out);
    assert_eq!(map_out, [Some((&prefix, &7)), None, Some((&prefix, &7))]);
    assert_eq!(set_out, [Some(&prefix), None, Some(&prefix)]);
    let original = map_out;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        map.longest_match_batch(&[miss], &mut map_out);
    }));
    assert!(failed.is_err());
    assert_eq!(map_out, original);
    let original = set_out;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        set.longest_match_batch(&[miss], &mut set_out);
    }));
    assert!(failed.is_err());
    assert_eq!(set_out, original);
    snapshot(&map);
    snapshot(&set);
}

#[test]
fn ipv4_bgp_oracle_and_retained_footprint() {
    let corpus = ipv4_bgp_10k_overlapping();
    for rules in [&corpus.rules, &corpus.rules_without_default] {
        let map = FrozenLpmMap::try_from_entries(
            rules
                .iter()
                .map(|&((bits, len), value)| {
                    (Ipv4Net::new(Ipv4Addr::from_bits(bits), len).unwrap(), value)
                })
                .collect(),
        )
        .unwrap();
        assert_eq!(map.len(), rules.len());
        let bytes = core::mem::size_of_val(&map) + map.heap_bytes();
        assert!(
            bytes <= 45 * rules.len(),
            "{bytes} bytes for {} rules",
            rules.len()
        );
        if rules.len() == 10_000 {
            eprintln!(
                "IPv4 10k retained footprint: {bytes} B ({:.3} B/rule)",
                f64::from(u32::try_from(bytes).unwrap()) / 10_000.0
            );
        }
        #[cfg(feature = "interval")]
        let compiled = map.compile_to_interval_map();

        for &bits in &corpus.probe_addrs {
            let addr = Ipv4Addr::from_bits(bits);
            let expected = oracle_lpm_ipv4(rules, bits);
            assert_eq!(
                map.longest_match(&addr)
                    .map(|(p, v)| ((p.network().to_bits(), p.prefix_len()), *v)),
                expected
            );
            #[cfg(feature = "interval")]
            assert_eq!(compiled.get(&addr).copied(), expected.map(|(_, v)| v));
        }
    }
}

#[test]
fn ipv6_bgp_oracle_across_word_seams_and_domain_edges() {
    let corpus = ipv6_bgp_2k_overlapping();
    for rules in [&corpus.rules, &corpus.rules_without_default] {
        let map = FrozenLpmMap::try_from_entries(
            rules
                .iter()
                .map(|&((bits, len), value)| {
                    (Ipv6Net::new(Ipv6Addr::from_bits(bits), len).unwrap(), value)
                })
                .collect(),
        )
        .unwrap();
        #[cfg(feature = "interval")]
        let compiled = map.compile_to_interval_map();

        for &bits in &corpus.probe_addrs {
            let addr = Ipv6Addr::from_bits(bits);
            let expected = oracle_lpm_ipv6(rules, bits);
            assert_eq!(
                map.longest_match(&addr)
                    .map(|(p, v)| ((p.network().to_bits(), p.prefix_len()), *v)),
                expected
            );
            #[cfg(feature = "interval")]
            assert_eq!(compiled.get(&addr).copied(), expected.map(|(_, v)| v));
        }
    }
}

#[cfg(feature = "interval")]
#[test]
fn interval_compilation_keeps_holes_extrema_and_equal_neighbors() {
    let corpus = bitnet4_exhaustive_corpus();
    for rules in corpus.sample_tables {
        let entries: Vec<_> = rules
            .iter()
            .map(|&((addr, len), value)| (Tiny::new(addr, len).unwrap(), value))
            .collect();
        let set =
            FrozenLpmSet::try_from_prefixes(entries.iter().map(|&(p, _)| p).collect()).unwrap();
        let map = FrozenLpmMap::try_from_entries(entries).unwrap();
        let compiled = map.compile_to_interval_map();
        let coverage = set.compile_to_interval_set();
        for addr in 0..16 {
            let expected = oracle_lpm_bitnet4(&rules, addr).map(|(_, v)| v);
            assert_eq!(compiled.get(&addr).copied(), expected);
            assert_eq!(coverage.contains(&addr), expected.is_some());
        }
        assert!(compiled.get(&16).is_none());
        assert!(!coverage.contains(&255));
    }

    let children = [
        (Tiny::new(0, 1).unwrap(), 8),
        (Tiny::new(8, 1).unwrap(), 8),
        (Tiny::new(0, 2).unwrap(), 8),
    ];
    let map = FrozenLpmMap::try_from_entries(children.to_vec())
        .unwrap()
        .compile_to_interval_map();
    assert_eq!(map.entry_count(), 1);
    assert_eq!(map.key_set().closed_intervals(), [(0, 15)]);

    let top = Ipv6Addr::from_bits(u128::MAX);
    let map = FrozenLpmMap::try_from_entries(vec![
        (Ipv6Net::new(Ipv6Addr::UNSPECIFIED, 0).unwrap(), 1),
        (Ipv6Net::new(top, 128).unwrap(), 2),
    ])
    .unwrap()
    .compile_to_interval_map();
    assert_eq!(map.get(&Ipv6Addr::UNSPECIFIED), Some(&1));
    assert_eq!(map.get(&Ipv6Addr::from_bits(u128::MAX - 1)), Some(&1));
    assert_eq!(map.get(&top), Some(&2));
}

#[cfg(feature = "ipnet-2")]
#[test]
fn ipnet_interop_rejects_host_bits_and_masks_explicitly() {
    let v4 = ipnet::Ipv4Net::new(Ipv4Addr::new(10, 1, 2, 3), 8).unwrap();
    assert_eq!(Ipv4Net::try_from(v4), Err(PrefixError::HostBits));
    let canonical = Ipv4Net::from_ipnet_masked(v4);
    assert_eq!(ipnet::Ipv4Net::from(canonical), v4.trunc());
    assert_eq!(Ipv4Net::try_from(v4.trunc()), Ok(canonical));

    let v6 = ipnet::Ipv6Net::new(Ipv6Addr::LOCALHOST, 64).unwrap();
    assert_eq!(Ipv6Net::try_from(v6), Err(PrefixError::HostBits));
    let canonical = Ipv6Net::from_ipnet_masked(v6);
    assert_eq!(ipnet::Ipv6Net::from(canonical), v6.trunc());
    assert_eq!(Ipv6Net::try_from(v6.trunc()), Ok(canonical));
}

#[cfg(feature = "cidr-0_3")]
#[test]
fn cidr_interop_round_trips_canonical_networks() {
    let v4 = cidr::Ipv4Cidr::new(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap();
    let v6 = cidr::Ipv6Cidr::new(Ipv6Addr::from_bits(u128::MAX), 128).unwrap();
    assert_eq!(cidr::Ipv4Cidr::from(Ipv4Net::from(v4)), v4);
    assert_eq!(cidr::Ipv6Cidr::from(Ipv6Net::from(v6)), v6);
}
