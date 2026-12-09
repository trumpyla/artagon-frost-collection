//! Differential longest-prefix-match oracles for IPv4, IPv6 and 4-bit words.

use core::net::{Ipv4Addr, Ipv6Addr};
use frost::domain::IntervalKey;
use frost::lpm::{BitNet, BitPrefix, FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net};

fn network(bits: u128, width: u8, len: u8) -> u128 {
    let host = u32::from(width - len);
    bits.checked_shr(host).map_or(0, |upper| upper << host)
}

fn last(net: u128, width: u8, len: u8) -> u128 {
    match 1_u128.checked_shl(u32::from(width - len)) {
        Some(size) => net | (size - 1),
        None => u128::MAX,
    }
}

fn verify<P: BitPrefix>(
    rules: &[(u128, u8, u8)],
    addr: impl Fn(u128) -> P::Addr,
    to_bits: impl Fn(P::Addr) -> u128,
    prefix: impl Fn(P::Addr, u8) -> P,
) where
    P::Addr: IntervalKey + core::fmt::Debug,
{
    let width = P::BITS;
    let universe_max = last(0, width, 0);
    let model: Vec<_> = rules
        .iter()
        .map(|&(raw, length, value)| {
            let len = length % (width + 1);
            let raw = raw & universe_max;
            (raw, network(raw, width, len), len, value)
        })
        .collect();
    let entries: Vec<_> = model
        .iter()
        .map(|&(raw, net, len, value)| {
            let rule = prefix(addr(raw), len);
            assert_eq!(to_bits(rule.network()), net);
            assert_eq!(
                rule.address_range(),
                addr(net)..=addr(last(net, width, len))
            );
            (rule, value)
        })
        .collect();
    let set = FrozenLpmSet::try_from_prefixes(entries.iter().map(|&(p, _)| p).collect()).unwrap();
    let map = FrozenLpmMap::try_from_entries(entries).unwrap();
    let flat_map = map.compile_to_interval_map();
    let flat_set = set.compile_to_interval_set();

    let boundaries = model.iter().flat_map(|&(raw, net, len, _)| {
        let end = last(net, width, len);
        [
            raw,
            net,
            end,
            net.saturating_sub(1),
            end.saturating_add(1).min(universe_max),
        ]
    });
    let small = if width == 4 { 0..16 } else { 0..0 };
    for bits in boundaries.chain([0, 1, universe_max]).chain(small) {
        // max_by_key keeps the last equal-length match, including duplicate prefixes.
        let expected = model
            .iter()
            .filter(|&&(_, net, len, _)| network(bits, width, len) == net)
            .max_by_key(|rule| rule.2)
            .map(|&(_, net, len, value)| (net, len, value));
        let addr = addr(bits);
        assert_eq!(
            map.longest_match(&addr)
                .map(|(p, &v)| (to_bits(p.network()), p.prefix_len(), v)),
            expected
        );
        assert_eq!(
            set.longest_match(&addr)
                .map(|p| (to_bits(p.network()), p.prefix_len())),
            expected.map(|(net, len, _)| (net, len))
        );
        assert_eq!(
            flat_map.get(&addr).copied(),
            expected.map(|(_, _, value)| value)
        );
        assert_eq!(flat_set.contains(&addr), expected.is_some());
    }
}

/// Builds canonical rules from a bounded sequence of address, length and value records.
pub fn check(data: &[u8]) {
    let rules: Vec<_> = data
        .chunks(18)
        .take(40)
        .map(|record| {
            let mut bytes = [0; 18];
            bytes[..record.len()].copy_from_slice(record);
            (
                u128::from_le_bytes(bytes[..16].try_into().unwrap()),
                bytes[16],
                bytes[17],
            )
        })
        .collect();
    verify::<Ipv4Net>(
        &rules,
        |bits| Ipv4Addr::from_bits(u32::try_from(bits).unwrap()),
        |addr| u128::from(addr.to_bits()),
        |addr, len| Ipv4Net::new_masked(addr, len).unwrap(),
    );
    verify::<Ipv6Net>(
        &rules,
        Ipv6Addr::from_bits,
        Ipv6Addr::to_bits,
        |addr, len| Ipv6Net::new_masked(addr, len).unwrap(),
    );
    verify::<BitNet<u8, 4>>(
        &rules,
        |bits| u8::try_from(bits).unwrap(),
        u128::from,
        |addr, len| BitNet::<u8, 4>::new_masked(addr, len).unwrap(),
    );
}

#[cfg(test)]
#[test]
fn replay_lpm_patricia_corpus() {
    for data in [
        include_bytes!("../corpus/lpm_patricia/default-hosts").as_slice(),
        include_bytes!("../corpus/lpm_patricia/overlap-duplicates").as_slice(),
    ] {
        check(data);
    }
    check(&[]);
}
