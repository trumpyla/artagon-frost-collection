//! Bounded canonical prefix, interval flattening, and coalescing proofs.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    extern crate alloc;

    use self::alloc::vec;
    use frost_interval::{
        FrozenIntervalSet,
        lpm::{BitNet, BitPrefix, FrozenLpmMap, FrozenLpmSet, PrefixError},
    };

    type Tiny = BitNet<u8, 4>;

    fn canonical(raw: u8, len: u8) {
        let addr = raw & 15;
        if len > 4 {
            assert_eq!(
                Tiny::new_masked(addr, len),
                Err(PrefixError::InvalidLength { len, width: 4 })
            );
            assert_eq!(
                Tiny::new(addr, len),
                Err(PrefixError::InvalidLength { len, width: 4 })
            );
            return;
        }
        let size = 1_u8 << (4 - len);
        let expected = addr / size * size;
        let masked = Tiny::new_masked(addr, len).unwrap();
        assert_eq!(masked.network(), expected);
        assert_eq!(masked.prefix_len(), len);
        assert_eq!(masked.address_range(), expected..=expected + (size - 1));
        assert_eq!(
            Tiny::new(addr, len),
            if addr == expected {
                Ok(masked)
            } else {
                Err(PrefixError::HostBits)
            }
        );
    }

    fn lpm_and_flattening(choice: u8, query: u8, default: bool) {
        let base = choice & 12;
        let addr = query & 15;
        let network = Tiny::new(base, 2).unwrap();
        let host = Tiny::new(base + 1, 4).unwrap();
        let root = Tiny::new(0, 0).unwrap();
        let mut rules = vec![(host, 2), (network, 1), (host, 3)];
        if default {
            rules.push((root, 0));
        }
        let set = FrozenLpmSet::try_from_prefixes(rules.iter().map(|&(p, _)| p).collect()).unwrap();
        let map = FrozenLpmMap::try_from_entries(rules).unwrap();
        let expected = if addr == base + 1 {
            Some((host, 3))
        } else if addr / 4 == base / 4 {
            Some((network, 1))
        } else {
            default.then_some((root, 0))
        };
        assert_eq!(map.longest_match(&addr).map(|(&p, &v)| (p, v)), expected);
        assert_eq!(set.longest_match(&addr).copied(), expected.map(|(p, _)| p));
        assert_eq!(
            map.compile_to_interval_map().get(&addr).copied(),
            expected.map(|(_, v)| v)
        );
        assert_eq!(
            set.compile_to_interval_set().contains(&addr),
            expected.is_some()
        );
    }

    fn coalescing(start: u8, length: u8, query: u8) {
        let start = start % 4;
        let join = start + 1;
        let last = join + length % 4;
        let set = FrozenIntervalSet::from_intervals([start..=join, (join + 1).min(last)..=last]);
        assert_eq!(set.closed_intervals(), [(start, last)]);
        assert_eq!(set.contains(&query), (start..=last).contains(&query));
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(2))]
    fn four_bit_prefix_mask_and_errors() {
        canonical(kani::any(), kani::any());
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(16))]
    fn longest_match_and_compiled_lookup_agree() {
        // Concrete rule bases and default flags keep rule Vec lengths concrete
        // so Rust's sort never enters symbolic quicksort (`median3_rec`), while
        // `query` remains symbolic across the full address domain.
        let query: u8 = kani::any();
        for base in [0_u8, 4, 8, 12] {
            for default in [false, true] {
                lpm_and_flattening(base, query, default);
            }
        }
    }

    #[cfg(kani)]
    #[cfg_attr(kani, kani::proof)]
    #[cfg_attr(kani, kani::unwind(8))]
    fn touching_discrete_spans_coalesce() {
        // Concrete `(start, length)` pairs keep `spans.retain` / `sort_unstable_by`
        // lengths concrete while `query` remains symbolic over all 256 `u8` values.
        let query: u8 = kani::any();
        for start in 0_u8..4 {
            for length in 0_u8..4 {
                coalescing(start, length, query);
            }
        }
    }

    #[test]
    fn native_four_bit_canonical_controls() {
        for addr in 0..16 {
            for len in 0..=5 {
                canonical(addr, len);
            }
        }
    }

    #[test]
    fn native_lpm_bridge_controls() {
        for base in [0, 4, 8, 12] {
            for addr in 0..16 {
                lpm_and_flattening(base, addr, false);
                lpm_and_flattening(base, addr, true);
            }
        }
    }

    #[test]
    fn native_disjoint_coalescing_controls() {
        for start in 0..4 {
            for length in 0..4 {
                for addr in 0..9 {
                    coalescing(start, length, addr);
                }
            }
        }
    }
}
