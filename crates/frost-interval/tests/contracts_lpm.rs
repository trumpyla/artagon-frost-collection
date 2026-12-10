//! Parameterized P0 contract conformance suite for `frost-interval::lpm`
//! (`FrozenLpmMap`, `FrozenLpmSet`, `BatchLpm`, `Ipv4Net`, `Ipv6Net`, `BitNet`,
//! `PrefixError`, `LpmBuildError`, and optional `interval` compilation bridge).
#![cfg(feature = "lpm")]
#![forbid(unsafe_code)]

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicUsize, Ordering};

use frost_core::read::{Len, SetContains, ValueRef};
use frost_interval::lpm::{
    BatchLpm, BitNet, BitPrefix, FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net, LpmPolicy,
    PrefixError,
};
use frost_test_support::contracts::ContractScope;
use frost_test_support::{assert_frost_batch, assert_frost_read, assert_frost_value, assert_lpm};

fn v4(a: u8, b: u8, c: u8, d: u8, len: u8) -> Ipv4Net {
    Ipv4Net::new(Ipv4Addr::new(a, b, c, d), len).expect("valid v4 prefix")
}

fn v6(bits: u128, len: u8) -> Ipv6Net {
    Ipv6Net::new(Ipv6Addr::from_bits(bits), len).expect("valid v6 prefix")
}

#[test]
#[allow(clippy::too_many_lines)]
fn lpm_ipv4_map_and_set_contracts() {
    let scope = ContractScope::new("FrozenLpmMap<Ipv4Net>", "lpm");

    // Empty, default, singleton, duplicate last-value-wins, /0 default route, /32 host route, overlaps.
    let empty_map: FrozenLpmMap<Ipv4Net, u32> = FrozenLpmMap::default();
    let empty_set: FrozenLpmSet<Ipv4Net> = FrozenLpmSet::default();
    assert!(empty_map.is_empty() && empty_map.heap_bytes() == 0);
    assert!(empty_set.is_empty() && empty_set.heap_bytes() == 0);
    assert!(!empty_map.contains_addr(&Ipv4Addr::new(10, 0, 0, 1)));
    assert!(!empty_set.contains_addr(&Ipv4Addr::new(10, 0, 0, 1)));
    assert_eq!(empty_map.entries().count(), 0);
    assert_eq!(empty_set.iter().count(), 0);

    let rules = vec![
        (v4(0, 0, 0, 0, 0), 1_u32),       // /0 default route
        (v4(10, 0, 0, 0, 8), 10),         // /8
        (v4(10, 1, 0, 0, 16), 20),        // /16
        (v4(10, 1, 0, 0, 16), 21),        // duplicate prefix -> last value (21) wins!
        (v4(10, 1, 2, 0, 24), 30),        // /24
        (v4(10, 1, 2, 7, 32), 40),        // /32 host route
        (v4(192, 168, 0, 0, 16), 50),     // separate subtree
        (v4(255, 255, 255, 255, 32), 60), // max IPv4 host route
    ];
    let probe_addrs = vec![
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::new(1, 2, 3, 4),
        Ipv4Addr::new(10, 0, 0, 1),
        Ipv4Addr::new(10, 1, 0, 1),
        Ipv4Addr::new(10, 1, 2, 6),
        Ipv4Addr::new(10, 1, 2, 7),
        Ipv4Addr::new(10, 1, 2, 8),
        Ipv4Addr::new(192, 168, 9, 9),
        Ipv4Addr::new(255, 255, 255, 254),
        Ipv4Addr::BROADCAST,
    ];
    let exact_probes = vec![
        v4(0, 0, 0, 0, 0),
        v4(10, 1, 0, 0, 16),
        v4(10, 1, 2, 7, 32),
        v4(10, 2, 0, 0, 16),
        v4(172, 16, 0, 0, 12),
    ];

    assert_lpm!(
        scope: scope.clone(),
        step: "ipv4_hierarchy_and_dups",
        rules: &rules,
        probe_addrs: &probe_addrs,
        exact_probes: &exact_probes,
        build: |rs: &[(Ipv4Net, u32)]| {
            FrozenLpmMap::try_from_entries_with_policy(rs.to_vec(), LpmPolicy::compact())
                .expect("lpm map")
        },
        prefix_matches: |p: &Ipv4Net, addr: &Ipv4Addr| p.contains_addr(addr),
        prefix_len: |p: &Ipv4Net| p.prefix_len(),
        longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            tbl.longest_match(addr).map(|(&p, &v)| (p, v))
        },
        trait_longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            <FrozenLpmMap<Ipv4Net, u32> as BatchLpm>::longest_match(tbl, addr)
                .map(|(&p, &v)| (p, v))
        },
        get_exact: |tbl: &FrozenLpmMap<Ipv4Net, u32>, p: &Ipv4Net| {
            let exact = tbl.exact_match(p).map(|(_, &v)| v);
            let via_val = <FrozenLpmMap<Ipv4Net, u32> as ValueRef<Ipv4Net>>::get_ref(tbl, p).copied();
            let via_contains = <FrozenLpmMap<Ipv4Net, u32> as SetContains<Ipv4Net>>::contains(tbl, p);
            assert_eq!(exact, via_val);
            assert_eq!(exact.is_some(), via_contains);
            exact
        },
    );

    // Table without /0 default route to test real misses!
    let no_default = vec![(v4(10, 0, 0, 0, 8), 10_u32), (v4(10, 1, 2, 7, 32), 40)];
    assert_lpm!(
        scope: scope.clone(),
        step: "ipv4_with_misses",
        rules: &no_default,
        probe_addrs: &probe_addrs,
        exact_probes: &exact_probes,
        build: |rs: &[(Ipv4Net, u32)]| FrozenLpmMap::try_from_entries(rs.to_vec()).expect("lpm"),
        prefix_matches: |p: &Ipv4Net, addr: &Ipv4Addr| p.contains_addr(addr),
        prefix_len: |p: &Ipv4Net| p.prefix_len(),
        longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            tbl.longest_match(addr).map(|(&p, &v)| (p, v))
        },
        trait_longest_match: |tbl: &FrozenLpmMap<Ipv4Net, u32>, addr: &Ipv4Addr| {
            <FrozenLpmMap<Ipv4Net, u32> as BatchLpm>::longest_match(tbl, addr)
                .map(|(&p, &v)| (p, v))
        },
        get_exact: |tbl: &FrozenLpmMap<Ipv4Net, u32>, p: &Ipv4Net| {
            tbl.exact_match(p).map(|(_, &v)| v)
        },
    );

    // Read contract (`R`), Clone/Debug (`V`), subnets/supernets/all_matches, and BatchLpm (`B`).
    let map = FrozenLpmMap::try_from_entries(rules.clone()).expect("map");
    assert_eq!(<FrozenLpmMap<Ipv4Net, u32> as Len>::len(&map), 7);
    assert!(map.heap_bytes() > 0);
    assert!(map.contains_addr(&Ipv4Addr::new(10, 1, 2, 7)));
    assert_eq!(map.all_matches(&Ipv4Addr::new(10, 1, 2, 7)).count(), 5);
    assert_eq!(map.subnets(&v4(10, 1, 0, 0, 16)).count(), 3);
    assert_eq!(map.supernets(&v4(10, 1, 2, 7, 32)).count(), 5);
    assert_eq!(map.subnets(&v4(172, 16, 0, 0, 12)).count(), 0);

    assert_frost_value!(
        scope: scope.clone(),
        original: &map,
        observe: |m: &FrozenLpmMap<Ipv4Net, u32>| {
            m.entries().map(|(&p, &v)| (p, v)).collect::<Vec<_>>()
        },
        mutate_clone: None::<fn(&mut FrozenLpmMap<Ipv4Net, u32>)>,
        flags: [clone],
    );
    assert_frost_value!(
        scope: scope.clone(),
        empty: Some(&empty_map),
        nonempty: &map,
        check_debug: |_is_empty, compact, _pretty| {
            assert!(compact.contains("FrozenLpmMap"));
        },
        flags: [debug],
    );

    let s0_p = v4(127, 0, 0, 1, 32);
    let s1_p = v4(127, 0, 0, 2, 32);
    let s0_v = 999_u32;
    let s1_v = 888_u32;
    let q_count = AtomicUsize::new(0);
    assert_frost_batch!(
        scope: scope,
        method: "longest_match_batch",
        receiver: &&map,
        queries: &probe_addrs,
        scalar: |m: &&FrozenLpmMap<Ipv4Net, u32>, a: &Ipv4Addr| {
            m.longest_match(a).map(|(&p, &v)| (p, v))
        },
        batch: |m: &&FrozenLpmMap<Ipv4Net, u32>,
                qs: &[Ipv4Addr],
                out: &mut [Option<(&Ipv4Net, &u32)>]| {
            m.longest_match_batch(qs, out);
        },
        trait_batch: |m: &&FrozenLpmMap<Ipv4Net, u32>,
                      qs: &[Ipv4Addr],
                      out: &mut [Option<(&Ipv4Net, &u32)>]| {
            <FrozenLpmMap<Ipv4Net, u32> as BatchLpm>::longest_match_batch(*m, qs, out);
        },
        oracle: |_idx, a: &Ipv4Addr| map.longest_match(a).map(|(&p, &v)| (p, v)),
        fresh_slots: |len, pass| {
            vec![
                Some(if pass == 0 {
                    (&s0_p, &s0_v)
                } else {
                    (&s1_p, &s1_v)
                });
                len
            ]
        },
        snapshot_slot: |slot: &Option<(&Ipv4Net, &u32)>| {
            slot.map(|(p, v)| (*p, std::ptr::from_ref(v) as usize, *v))
        },
        project_out: |slot: &Option<(&Ipv4Net, &u32)>| slot.map(|(&p, &v)| (p, v)),
        query_count: || q_count.load(Ordering::Relaxed),
    );

    // FrozenLpmSet read (`R`), Clone/Debug (`V`), exact/subnets/supernets/all_matches, BatchLpm (`B`).
    let set_scope = ContractScope::new("FrozenLpmSet<Ipv4Net>", "lpm");
    let set_fixtures: Vec<(&str, Vec<Ipv4Net>)> = vec![
        ("empty", vec![]),
        ("singleton", vec![v4(10, 0, 0, 0, 8)]),
        (
            "dups",
            vec![v4(10, 0, 0, 0, 8), v4(10, 0, 0, 0, 8), v4(10, 1, 0, 0, 16)],
        ),
    ];
    assert_frost_read!(
        scope: set_scope.clone(),
        fixtures: &set_fixtures,
        build: |ps: &Vec<Ipv4Net>| FrozenLpmSet::try_from_prefixes(ps.clone()).expect("lpm set"),
        oracle: |ps: &Vec<Ipv4Net>| {
            let mut v = ps.clone();
            v.sort();
            v.dedup();
            v
        },
        len: FrozenLpmSet::len,
        trait_len: <FrozenLpmSet<Ipv4Net> as Len>::len,
        is_empty: FrozenLpmSet::is_empty,
        trait_is_empty: <FrozenLpmSet<Ipv4Net> as Len>::is_empty,
        observe: |s: &FrozenLpmSet<Ipv4Net>| s.iter().copied().collect(),
        normalize: |v| v,
    );

    let set =
        FrozenLpmSet::try_from_prefixes(rules.iter().map(|(p, _)| *p).collect()).expect("lpm set");
    assert!(set.heap_bytes() > 0);
    assert!(set.contains_addr(&Ipv4Addr::new(10, 1, 2, 7)));
    assert_eq!(
        set.exact_match(&v4(10, 1, 0, 0, 16)),
        Some(&v4(10, 1, 0, 0, 16))
    );
    assert!(<FrozenLpmSet<Ipv4Net> as SetContains<Ipv4Net>>::contains(
        &set,
        &v4(10, 1, 0, 0, 16)
    ));
    assert_eq!(set.all_matches(&Ipv4Addr::new(10, 1, 2, 7)).count(), 5);
    assert_eq!(set.subnets(&v4(10, 1, 0, 0, 16)).count(), 3);
    assert_eq!(set.supernets(&v4(10, 1, 2, 7, 32)).count(), 5);

    assert_frost_batch!(
        scope: set_scope,
        method: "longest_match_batch",
        receiver: &&set,
        queries: &probe_addrs,
        scalar: |s: &&FrozenLpmSet<Ipv4Net>, a: &Ipv4Addr| s.longest_match(a).copied(),
        batch: |s: &&FrozenLpmSet<Ipv4Net>, qs: &[Ipv4Addr], out: &mut [Option<&Ipv4Net>]| {
            s.longest_match_batch(qs, out);
        },
        trait_batch: |s: &&FrozenLpmSet<Ipv4Net>, qs: &[Ipv4Addr], out: &mut [Option<&Ipv4Net>]| {
            <FrozenLpmSet<Ipv4Net> as BatchLpm>::longest_match_batch(*s, qs, out);
        },
        oracle: |_idx, a: &Ipv4Addr| set.longest_match(a).copied(),
        fresh_slots: |len, pass| vec![Some(if pass == 0 { &s0_p } else { &s1_p }); len],
        snapshot_slot: |slot| slot.copied(),
        project_out: |slot| slot.copied(),
        query_count: || q_count.load(Ordering::Relaxed),
    );
}

#[test]
fn lpm_ipv6_bitnet_and_prefix_error_contracts() {
    let scope = ContractScope::new("FrozenLpmMap<Ipv6Net>", "lpm");

    let rules = vec![
        (v6(0, 0), 1_u32),                    // ::/0
        (v6(0x2001_0db8_u128 << 96, 32), 10), // 2001:db8::/32
        (v6(0x2001_0db8_0001_u128 << 80, 48), 20),
        (v6(u128::MAX, 128), 30), // ffff:..:ffff/128
    ];
    let addrs = vec![
        Ipv6Addr::UNSPECIFIED,
        Ipv6Addr::from_bits(0x2001_0db8_u128 << 96),
        Ipv6Addr::from_bits((0x2001_0db8_0001_u128 << 80) | 0x42),
        Ipv6Addr::from_bits(u128::MAX),
        Ipv6Addr::from_bits(u128::MAX - 1),
    ];
    let exacts = vec![v6(0, 0), v6(u128::MAX, 128), v6(0xfe80_u128 << 112, 10)];

    assert_lpm!(
        scope: scope,
        step: "ipv6_0_to_128",
        rules: &rules,
        probe_addrs: &addrs,
        exact_probes: &exacts,
        build: |rs: &[(Ipv6Net, u32)]| FrozenLpmMap::try_from_entries(rs.to_vec()).expect("v6"),
        prefix_matches: |p: &Ipv6Net, a: &Ipv6Addr| p.contains_addr(a),
        prefix_len: |p: &Ipv6Net| p.prefix_len(),
        longest_match: |tbl: &FrozenLpmMap<Ipv6Net, u32>, a: &Ipv6Addr| {
            tbl.longest_match(a).map(|(&p, &v)| (p, v))
        },
        trait_longest_match: |tbl: &FrozenLpmMap<Ipv6Net, u32>, a: &Ipv6Addr| {
            <FrozenLpmMap<Ipv6Net, u32> as BatchLpm>::longest_match(tbl, a).map(|(&p, &v)| (p, v))
        },
        get_exact: |tbl: &FrozenLpmMap<Ipv6Net, u32>, p: &Ipv6Net| {
            tbl.exact_match(p).map(|(_, &v)| v)
        },
    );

    // Exercise all `BitWord` widths (`u8`, `u16`, `u32`, `u64`, `u128`), `BitNet::new_masked`,
    // `Ipv4Net::new_masked`, `Ipv6Net::new_masked`, `address_range`, `contains_prefix`, `Display`/`Debug`,
    // and ALL 4 `PrefixError` variants!
    let b4 = BitNet::<u8, 4>::new_masked(0b1111, 2).expect("masked 4-bit");
    assert_eq!(b4.network(), 0b1100);
    assert_eq!(b4.address_range(), 0b1100..=0b1111);
    assert!(b4.contains_addr(&0b1101));
    assert!(!b4.contains_addr(&0b1_0000));
    assert!(b4.contains_prefix(&BitNet::<u8, 4>::new(0b1110, 3).expect("child")));
    assert_eq!(format!("{b4}"), "12/2");
    assert_eq!(format!("{b4:?}"), "12/2");

    let b16 = BitNet::<u16>::new_masked(0xabcd, 8).expect("u16");
    let b32 = BitNet::<u32>::new_masked(0x1234_5678, 16).expect("u32");
    let b64 = BitNet::<u64>::new_masked(0xfedc_ba98_7654_3210, 32).expect("u64");
    let b128 = BitNet::<u128>::new_masked(u128::MAX, 64).expect("u128");
    assert_eq!(b16.network(), 0xab00);
    assert_eq!(b32.network(), 0x1234_0000);
    assert_eq!(b64.network(), 0xfedc_ba98_0000_0000);
    assert_eq!(b128.network(), u128::MAX << 64);

    let m4 = Ipv4Net::new_masked(Ipv4Addr::new(10, 1, 2, 3), 24).expect("masked v4");
    assert_eq!(format!("{m4}"), "10.1.2.0/24");
    assert_eq!(format!("{m4:?}"), "10.1.2.0/24");
    assert_eq!(
        m4.address_range(),
        Ipv4Addr::new(10, 1, 2, 0)..=Ipv4Addr::new(10, 1, 2, 255)
    );

    let m6 = Ipv6Net::new_masked(Ipv6Addr::from_bits(u128::MAX), 16).expect("masked v6");
    assert!(!format!("{m6}").is_empty() && !format!("{m6:?}").is_empty());

    assert_eq!(
        BitNet::<u8, 12>::new(0, 0),
        Err(PrefixError::InvalidWidth {
            width: 12,
            word_width: 8
        })
    );
    assert_eq!(
        BitNet::<u8, 4>::new(0, 5),
        Err(PrefixError::InvalidLength { len: 5, width: 4 })
    );
    assert_eq!(
        BitNet::<u8, 4>::new(16, 4),
        Err(PrefixError::AddressOutOfRange)
    );
    assert_eq!(
        Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 1), 8),
        Err(PrefixError::HostBits)
    );
    for err in [
        PrefixError::InvalidWidth {
            width: 12,
            word_width: 8,
        },
        PrefixError::InvalidLength { len: 33, width: 32 },
        PrefixError::AddressOutOfRange,
        PrefixError::HostBits,
    ] {
        assert_ne!(err.to_string(), "");
    }
}

#[cfg(feature = "interval")]
#[test]
fn lpm_compile_to_interval_bridge_contracts() {
    let empty_map: FrozenLpmMap<BitNet<u8, 4>, u32> = FrozenLpmMap::default();
    assert!(empty_map.compile_to_interval_map().is_empty());
    let empty_set: FrozenLpmSet<BitNet<u8, 4>> = FrozenLpmSet::default();
    assert!(empty_set.compile_to_interval_set().is_empty());

    let rules = vec![
        (BitNet::<u8, 4>::new(0, 0).expect("/0"), 1_u32),
        (BitNet::<u8, 4>::new(4, 2).expect("4/2"), 2),
        (BitNet::<u8, 4>::new(6, 3).expect("6/3"), 3),
        (BitNet::<u8, 4>::new(12, 2).expect("12/2"), 1),
    ];
    let map = FrozenLpmMap::try_from_entries(rules.clone()).expect("map");
    let compiled_map = map.compile_to_interval_map();
    for addr in 0_u8..16 {
        assert_eq!(
            compiled_map.get(&addr).copied(),
            map.longest_match(&addr).map(|(_, &v)| v),
            "compiled interval map must agree at addr={addr}"
        );
    }

    let set = FrozenLpmSet::try_from_prefixes(vec![
        BitNet::<u8, 4>::new(4, 2).expect("4/2"),
        BitNet::<u8, 4>::new(12, 3).expect("12/3"),
    ])
    .expect("set");
    let compiled_set = set.compile_to_interval_set();
    for addr in 0_u8..16 {
        assert_eq!(compiled_set.contains(&addr), set.contains_addr(&addr));
    }
}
