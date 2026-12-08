//! Search service names, static ports, timestamps and IPv4 routes.
#![forbid(unsafe_code)]

use frost::lpm::{FrozenLpmMap, Ipv4Net};
use frost::mphf::FrozenMphfMap;
use frost::prefix::FrozenPrefixSet;
use frost::read::ValueRef;
use frost::succinct::FrozenEliasFanoSet;
use std::net::Ipv4Addr;

fn main() {
    let services: FrozenPrefixSet<String> = ["api", "api/v2", "web"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(services.longest_prefix("api/v2/search"), Some("api/v2"));

    let ports = FrozenMphfMap::try_from_unique_entries(vec![(String::from("https"), 443)]).unwrap();
    assert_eq!(ports.get_ref("https"), Some(&443));
    assert_eq!(ports.get_ref("ssh"), None);

    let timestamps = FrozenEliasFanoSet::try_from_iter([12_u64, 30, 60]).unwrap();
    assert_eq!(timestamps.rank(&42), 2);
    assert_eq!(timestamps.select(2), Some(60));

    let local = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap();
    let subnet = Ipv4Net::new(Ipv4Addr::new(10, 1, 0, 0), 16).unwrap();
    let routes =
        FrozenLpmMap::try_from_entries(vec![(local, "gateway"), (subnet, "local")]).unwrap();
    let addr = Ipv4Addr::new(10, 1, 2, 3);
    assert_eq!(routes.longest_match(&addr), Some((&subnet, &"local")));
    let intervals = routes.compile_to_interval_map();
    assert_eq!(intervals.get(&addr), Some(&"local"));
    assert_eq!(intervals.get(&Ipv4Addr::new(10, 2, 0, 1)), Some(&"gateway"));
}

#[test]
fn exotic_index_queries() {
    main();
}
