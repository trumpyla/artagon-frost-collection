//! Run as one process so the allocator measurement has no libtest workers.
#![forbid(unsafe_code)]

use core::{hint::black_box, net::Ipv4Addr};
use frost_interval::lpm::{BatchLpm, FrozenLpmMap, FrozenLpmSet, Ipv4Net};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn zero<T>(name: &str, mut query: impl FnMut() -> T) {
    let _ = black_box(query());
    for _ in 0..50 {
        let region = Region::new(GLOBAL);
        let result = black_box(query());
        let stats = region.change();
        drop(result);
        assert_eq!(stats.allocations, 0, "{name}: {stats:?}");
        assert_eq!(stats.reallocations, 0, "{name}: {stats:?}");
        assert_eq!(stats.bytes_allocated, 0, "{name}: {stats:?}");
    }
}

fn main() {
    let region = Region::new(GLOBAL);
    let mut control = Vec::with_capacity(black_box(1));
    control.push(black_box(1_u64));
    assert!(region.change().allocations > 0);
    let region = Region::new(GLOBAL);
    control.push(black_box(2_u64));
    black_box(&control);
    assert!(region.change().reallocations > 0);
    drop(control);

    let addr = Ipv4Addr::new(10, 1, 2, 3);
    let query = Ipv4Net::new_masked(addr, 8).unwrap();
    let parent = Ipv4Net::new(Ipv4Addr::UNSPECIFIED, 0).unwrap();
    let host = Ipv4Net::new(addr, 32).unwrap();
    let set = FrozenLpmSet::try_from_prefixes(vec![parent, host]).unwrap();
    let map = FrozenLpmMap::try_from_entries(vec![(parent, 1), (host, 2)]).unwrap();

    zero("map longest", || map.longest_match(black_box(&addr)));
    zero("map exact", || map.exact_match(black_box(&host)));
    zero("map ancestor iteration", || {
        map.all_matches(black_box(&addr)).count()
    });
    zero("map subnet iteration", || {
        map.subnets(black_box(&query)).count()
    });
    zero("map supernet iteration", || {
        map.supernets(black_box(&query)).count()
    });
    zero("map batch", || {
        let mut output = [None; 2];
        map.longest_match_batch(black_box(&[addr, Ipv4Addr::LOCALHOST]), &mut output);
        output
    });
    zero("set coverage", || set.contains_addr(black_box(&addr)));
    zero("set longest", || set.longest_match(black_box(&addr)));
    zero("set exact", || set.exact_match(black_box(&host)));
    zero("set ancestor iteration", || {
        set.all_matches(black_box(&addr)).count()
    });
    zero("set subnet iteration", || {
        set.subnets(black_box(&query)).count()
    });
    zero("set supernet iteration", || {
        set.supernets(black_box(&query)).count()
    });
    zero("set batch", || {
        let mut output = [None; 2];
        set.longest_match_batch(black_box(&[addr, Ipv4Addr::LOCALHOST]), &mut output);
        output
    });
    println!("LPM: 13 borrowed query paths x 50 runs, no allocations or reallocations");
}
