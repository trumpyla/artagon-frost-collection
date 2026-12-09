//! Isolated downstream harness for frozen-only exotic structures and filters.
//!
//! This crate depends only on the `frost` facade. It exercises the boundaries
//! of the `prefix`, `mphf`, `succinct`, `lpm`, and `filter` features:
//!
//! 1. The `Prefix`, `Mphf` and `EliasFano` profiles are frozen-only: no
//!    `Mutable*` family alias resolves for them, and every `Frozen*` alias does.
//! 2. `FrozenLpmMap` and `FrozenLpmSet` answer network-prefix queries, not
//!    address queries, through the generic read traits, and they are not
//!    profile markers.
//! 3. `SnapshotStore` admits the frozen exotic values and rejects mutable and
//!    non-`SnapshotValue` values.
//! 4. Approximate filters and keyless static functions do not satisfy exact
//!    set and map capabilities.
//! 5. Verified prefilters require frozen exact collections for construction
//!    and reads, expose no mutation, and enforce recursive snapshot admission.
//! 6. The internal `__private`, `sealed` and plan paths stay out of reach.
//!
//! `scripts/check-compile-fail.sh` grades the `cfg(frost_compile_fail_probe)`
//! items below. The rustdoc examples here are the `compile_fail` pairs that
//! `make doctest-codes` checks with the pinned nightly. Each negative example
//! has a fallback block that fails with the same code when its feature is off,
//! and each one has a compiling sibling.
//!
//! A frozen-only profile has no mutable set:
//!
//! ```compile_fail,E0277
//! # #[cfg(all(feature = "alloc", feature = "prefix"))]
//! # {
//! use frost::profile::{MutableSet, Prefix};
//! let _: Option<MutableSet<String, Prefix>> = None;
//! # }
//! # #[cfg(not(all(feature = "alloc", feature = "prefix")))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! Its frozen alias resolves:
//!
//! ```
//! # #[cfg(all(feature = "alloc", feature = "prefix"))]
//! # {
//! use frost::profile::{FrozenSet, Prefix};
//! let set: FrozenSet<String, Prefix> = [String::from("urn:a")].into_iter().collect();
//! assert!(set.contains("urn:a"));
//! # }
//! ```
//!
//! A longest-prefix-match set is not an address set:
//!
//! ```compile_fail,E0277
//! # #[cfg(feature = "lpm")]
//! # {
//! use core::net::Ipv4Addr;
//! use frost::lpm::{FrozenLpmSet, Ipv4Net};
//! use frost::read::SetContains;
//! fn require<T: SetContains<Ipv4Addr>>() {}
//! require::<FrozenLpmSet<Ipv4Net>>();
//! # }
//! # #[cfg(not(feature = "lpm"))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! It is a set of networks, and it answers address queries by name:
//!
//! ```
//! # #[cfg(feature = "lpm")]
//! # {
//! use core::net::Ipv4Addr;
//! use frost::lpm::{FrozenLpmSet, Ipv4Net};
//! use frost::read::SetContains;
//! let net = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8).expect("canonical prefix");
//! let Ok(set) = FrozenLpmSet::try_from_prefixes(vec![net]) else {
//!     panic!("one prefix fits the table");
//! };
//! assert!(SetContains::contains(&set, &net));
//! assert!(set.contains_addr(&Ipv4Addr::new(10, 1, 2, 3)));
//! # }
//! ```
//!
//! `SnapshotStore` rejects a vector of frozen tries:
//!
//! ```compile_fail,E0277
//! # #[cfg(all(feature = "arc-swap-1", feature = "prefix"))]
//! # {
//! use frost::concurrent::SnapshotStore;
//! use frost::prefix::FrozenPrefixSet;
//! let _store = SnapshotStore::new(vec![FrozenPrefixSet::<String>::new()]);
//! # }
//! # #[cfg(not(all(feature = "arc-swap-1", feature = "prefix")))]
//! # {
//! #   use frost::profile::SetProfile;
//! #   struct LocalKey;
//! #   struct LocalProfileMarker;
//! #   impl SetProfile<LocalKey> for LocalProfileMarker {
//! #       type Frozen = ();
//! #   }
//! # }
//! ```
//!
//! It publishes one frozen trie:
//!
//! ```
//! # #[cfg(all(feature = "arc-swap-1", feature = "prefix"))]
//! # {
//! use frost::concurrent::SnapshotStore;
//! use frost::prefix::FrozenPrefixSet;
//! let set: FrozenPrefixSet<String> = [String::from("a")].into_iter().collect();
//! let store = SnapshotStore::new(set);
//! assert!(store.load().contains("a"));
//! # }
//! ```
//!
//! The MPHF build plan stays internal:
//!
//! ```compile_fail,E0432
//! # #[cfg(feature = "mphf")]
//! # {
//! use frost::mphf::MphfPlan;
//! # }
//! # #[cfg(not(feature = "mphf"))]
//! # {
//! #   use nonexistent_mod::Item;
//! # }
//! ```
//!
//! The MPHF index is public:
//!
//! ```
//! # #[cfg(feature = "mphf")]
//! # {
//! use frost::mphf::{FrozenMphfSet, MphfIndex};
//! let set = FrozenMphfSet::<u64>::new();
//! let _index: &MphfIndex = set.index();
//! # }
//! ```
//!
//! The prefix macro support module stays hidden:
//!
//! ```compile_fail,E0433
//! # #[cfg(feature = "prefix")]
//! # {
//! let _ = core::any::type_name::<frost::prefix::__private::String>();
//! # }
//! # #[cfg(not(feature = "prefix"))]
//! # {
//! #   let _ = nonexistent_mod::Item;
//! # }
//! ```
//!
//! The prefix newtype macro works through the facade:
//!
//! ```
//! # #[cfg(feature = "prefix")]
//! # {
//! use frost::prefix::{FrozenPrefixSet, newtype_prefix_key};
//! #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
//! struct Urn(String);
//! newtype_prefix_key!(Urn(String));
//! let set: FrozenPrefixSet<Urn> = [Urn(String::from("urn:a"))].into_iter().collect();
//! assert!(set.contains("urn:a"));
//! # }
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![forbid(unexpected_cfgs)]

#[cfg(any(
    feature = "alloc",
    feature = "int-set",
    feature = "interval",
    feature = "prefix",
    feature = "mphf",
    feature = "succinct",
    feature = "lpm",
    feature = "filter"
))]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

/// Local newtype key built through the public `newtype_prefix_key!` macro.
#[cfg(feature = "prefix")]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Urn(pub alloc::string::String);

#[cfg(feature = "prefix")]
frost::prefix::newtype_prefix_key!(Urn(String));

/// Local wrapper around a frozen trie. A downstream type cannot implement
/// `SnapshotValue`, so `SnapshotStore` rejects it; its field publishes.
#[cfg(feature = "prefix")]
pub struct LocalPrefixWrapper(pub frost::prefix::FrozenPrefixSet<alloc::string::String>);

// ===========================================================================
// Structured Compile-Fail Probes (graded by scripts/check-compile-fail.sh)
// ===========================================================================

// --- 1. Frozen-only firewalls: no `Mutable*` alias for an exotic profile ---

#[cfg(all(
    feature = "alloc",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_mutable_set_prefix"
))]
pub fn __probe_e0277_mutable_set_prefix() {
    use alloc::string::String;
    use frost::profile::{MutableSet, Prefix};
    let _: Option<MutableSet<String, Prefix>> = None; //^ TARGET(e0277_mutable_set_prefix)
}

#[cfg(all(
    feature = "alloc",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_mutable_map_prefix"
))]
pub fn __probe_e0277_mutable_map_prefix() {
    use alloc::string::String;
    use frost::profile::{MutableMap, Prefix};
    let _: Option<MutableMap<String, u8, Prefix>> = None; //^ TARGET(e0277_mutable_map_prefix)
}

#[cfg(all(
    feature = "alloc",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_mutable_bag_prefix"
))]
pub fn __probe_e0277_mutable_bag_prefix() {
    use alloc::string::String;
    use frost::profile::{MutableBag, Prefix};
    let _: Option<MutableBag<String, Prefix>> = None; //^ TARGET(e0277_mutable_bag_prefix)
}

#[cfg(all(
    feature = "alloc",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_mutable_multimap_prefix"
))]
pub fn __probe_e0277_mutable_multimap_prefix() {
    use alloc::string::String;
    use frost::profile::{MutableMultimap, Prefix};
    let _: Option<MutableMultimap<String, u8, Prefix>> = None; //^ TARGET(e0277_mutable_multimap_prefix)
}

#[cfg(all(
    feature = "alloc",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_mutable_set_multimap_prefix"
))]
pub fn __probe_e0277_mutable_set_multimap_prefix() {
    use alloc::string::String;
    use frost::profile::{MutableSetMultimap, Prefix};
    let _: Option<MutableSetMultimap<String, u8, Prefix>> = None; //^ TARGET(e0277_mutable_set_multimap_prefix)
}

#[cfg(all(
    feature = "alloc",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_mutable_set_mphf"
))]
pub fn __probe_e0277_mutable_set_mphf() {
    use frost::profile::{Mphf, MutableSet};
    let _: Option<MutableSet<u64, Mphf>> = None; //^ TARGET(e0277_mutable_set_mphf)
}

#[cfg(all(
    feature = "alloc",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_mutable_map_mphf"
))]
pub fn __probe_e0277_mutable_map_mphf() {
    use frost::profile::{Mphf, MutableMap};
    let _: Option<MutableMap<u64, u8, Mphf>> = None; //^ TARGET(e0277_mutable_map_mphf)
}

#[cfg(all(
    feature = "alloc",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_mutable_bag_mphf"
))]
pub fn __probe_e0277_mutable_bag_mphf() {
    use frost::profile::{Mphf, MutableBag};
    let _: Option<MutableBag<u64, Mphf>> = None; //^ TARGET(e0277_mutable_bag_mphf)
}

#[cfg(all(
    feature = "alloc",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_mutable_multimap_mphf"
))]
pub fn __probe_e0277_mutable_multimap_mphf() {
    use frost::profile::{Mphf, MutableMultimap};
    let _: Option<MutableMultimap<u64, u8, Mphf>> = None; //^ TARGET(e0277_mutable_multimap_mphf)
}

#[cfg(all(
    feature = "alloc",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_mutable_set_multimap_mphf"
))]
pub fn __probe_e0277_mutable_set_multimap_mphf() {
    use frost::profile::{Mphf, MutableSetMultimap};
    let _: Option<MutableSetMultimap<u64, u8, Mphf>> = None; //^ TARGET(e0277_mutable_set_multimap_mphf)
}

#[cfg(all(
    feature = "alloc",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_mutable_set_elias_fano"
))]
pub fn __probe_e0277_mutable_set_elias_fano() {
    use frost::profile::{EliasFano, MutableSet};
    let _: Option<MutableSet<u64, EliasFano>> = None; //^ TARGET(e0277_mutable_set_elias_fano)
}

#[cfg(all(
    feature = "alloc",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_mutable_map_elias_fano"
))]
pub fn __probe_e0277_mutable_map_elias_fano() {
    use frost::profile::{EliasFano, MutableMap};
    let _: Option<MutableMap<u64, u8, EliasFano>> = None; //^ TARGET(e0277_mutable_map_elias_fano)
}

#[cfg(all(
    feature = "alloc",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_mutable_bag_elias_fano"
))]
pub fn __probe_e0277_mutable_bag_elias_fano() {
    use frost::profile::{EliasFano, MutableBag};
    let _: Option<MutableBag<u64, EliasFano>> = None; //^ TARGET(e0277_mutable_bag_elias_fano)
}

#[cfg(all(
    feature = "alloc",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_mutable_multimap_elias_fano"
))]
pub fn __probe_e0277_mutable_multimap_elias_fano() {
    use frost::profile::{EliasFano, MutableMultimap};
    let _: Option<MutableMultimap<u64, u8, EliasFano>> = None; //^ TARGET(e0277_mutable_multimap_elias_fano)
}

#[cfg(all(
    feature = "alloc",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_mutable_set_multimap_elias_fano"
))]
pub fn __probe_e0277_mutable_set_multimap_elias_fano() {
    use frost::profile::{EliasFano, MutableSetMultimap};
    let _: Option<MutableSetMultimap<u64, u8, EliasFano>> = None; //^ TARGET(e0277_mutable_set_multimap_elias_fano)
}

// --- 2. LPM firewall: prefix tables are not address sets or profiles -------

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_set_contains_ipv4_addr"
))]
pub fn __probe_e0277_lpm_map_set_contains_ipv4_addr() {
    fn require<T: frost::read::SetContains<core::net::Ipv4Addr>>() {}
    require::<frost::lpm::FrozenLpmMap<frost::lpm::Ipv4Net, u8>>(); //^ TARGET(e0277_lpm_map_set_contains_ipv4_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_set_contains_ipv6_addr"
))]
pub fn __probe_e0277_lpm_map_set_contains_ipv6_addr() {
    fn require<T: frost::read::SetContains<core::net::Ipv6Addr>>() {}
    require::<frost::lpm::FrozenLpmMap<frost::lpm::Ipv6Net, u8>>(); //^ TARGET(e0277_lpm_map_set_contains_ipv6_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_set_contains_ipv4_addr"
))]
pub fn __probe_e0277_lpm_set_set_contains_ipv4_addr() {
    fn require<T: frost::read::SetContains<core::net::Ipv4Addr>>() {}
    require::<frost::lpm::FrozenLpmSet<frost::lpm::Ipv4Net>>(); //^ TARGET(e0277_lpm_set_set_contains_ipv4_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_set_contains_ipv6_addr"
))]
pub fn __probe_e0277_lpm_set_set_contains_ipv6_addr() {
    fn require<T: frost::read::SetContains<core::net::Ipv6Addr>>() {}
    require::<frost::lpm::FrozenLpmSet<frost::lpm::Ipv6Net>>(); //^ TARGET(e0277_lpm_set_set_contains_ipv6_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_value_ref_ipv4_addr"
))]
pub fn __probe_e0277_lpm_map_value_ref_ipv4_addr() {
    fn require<T: frost::read::ValueRef<core::net::Ipv4Addr>>() {}
    require::<frost::lpm::FrozenLpmMap<frost::lpm::Ipv4Net, u8>>(); //^ TARGET(e0277_lpm_map_value_ref_ipv4_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_value_ref_ipv6_addr"
))]
pub fn __probe_e0277_lpm_map_value_ref_ipv6_addr() {
    fn require<T: frost::read::ValueRef<core::net::Ipv6Addr>>() {}
    require::<frost::lpm::FrozenLpmMap<frost::lpm::Ipv6Net, u8>>(); //^ TARGET(e0277_lpm_map_value_ref_ipv6_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_value_ref_ipv4_addr"
))]
pub fn __probe_e0277_lpm_set_value_ref_ipv4_addr() {
    fn require<T: frost::read::ValueRef<core::net::Ipv4Addr>>() {}
    require::<frost::lpm::FrozenLpmSet<frost::lpm::Ipv4Net>>(); //^ TARGET(e0277_lpm_set_value_ref_ipv4_addr)
}

#[cfg(all(
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_value_ref_ipv6_addr"
))]
pub fn __probe_e0277_lpm_set_value_ref_ipv6_addr() {
    fn require<T: frost::read::ValueRef<core::net::Ipv6Addr>>() {}
    require::<frost::lpm::FrozenLpmSet<frost::lpm::Ipv6Net>>(); //^ TARGET(e0277_lpm_set_value_ref_ipv6_addr)
}

// Option A: an LPM table is a collection, never a profile marker of an alias.

#[cfg(all(
    feature = "alloc",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_set_profile_marker"
))]
pub fn __probe_e0277_lpm_map_set_profile_marker() {
    use frost::lpm::{FrozenLpmMap, Ipv4Net};
    let _: Option<frost::profile::FrozenSet<Ipv4Net, FrozenLpmMap<Ipv4Net, u8>>> = None; //^ TARGET(e0277_lpm_map_set_profile_marker)
}

#[cfg(all(
    feature = "alloc",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_set_profile_marker"
))]
pub fn __probe_e0277_lpm_set_set_profile_marker() {
    use frost::lpm::{FrozenLpmSet, Ipv4Net};
    let _: Option<frost::profile::FrozenSet<Ipv4Net, FrozenLpmSet<Ipv4Net>>> = None; //^ TARGET(e0277_lpm_set_set_profile_marker)
}

#[cfg(all(
    feature = "alloc",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_map_map_profile_marker"
))]
pub fn __probe_e0277_lpm_map_map_profile_marker() {
    use frost::lpm::{FrozenLpmMap, Ipv4Net};
    let _: Option<frost::profile::FrozenMap<Ipv4Net, u8, FrozenLpmMap<Ipv4Net, u8>>> = None; //^ TARGET(e0277_lpm_map_map_profile_marker)
}

#[cfg(all(
    feature = "alloc",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_lpm_set_map_profile_marker"
))]
pub fn __probe_e0277_lpm_set_map_profile_marker() {
    use frost::lpm::{FrozenLpmSet, Ipv4Net};
    let _: Option<frost::profile::FrozenMap<Ipv4Net, u8, FrozenLpmSet<Ipv4Net>>> = None; //^ TARGET(e0277_lpm_set_map_profile_marker)
}

// --- 3. `SnapshotStore` admission ------------------------------------------

#[cfg(all(
    feature = "arc-swap-1",
    frost_compile_fail_probe = "e0277_snapshot_store_mutable_set"
))]
pub fn __probe_e0277_snapshot_store_mutable_set() {
    use alloc::string::String;
    use frost::concurrent::SnapshotStore;
    let _store = SnapshotStore::new(frost::profile::MutableSet::<String>::new()); //^ TARGET(e0277_snapshot_store_mutable_set)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_snapshot_store_vec_of_prefix_sets"
))]
pub fn __probe_e0277_snapshot_store_vec_of_prefix_sets() {
    use alloc::string::String;
    use alloc::vec;
    use frost::concurrent::SnapshotStore;
    use frost::prefix::FrozenPrefixSet;
    let _store = SnapshotStore::new(vec![FrozenPrefixSet::<String>::new()]); //^ TARGET(e0277_snapshot_store_vec_of_prefix_sets)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "prefix",
    frost_compile_fail_probe = "e0277_snapshot_store_local_wrapper"
))]
pub fn __probe_e0277_snapshot_store_local_wrapper() {
    use frost::concurrent::SnapshotStore;
    use frost::prefix::FrozenPrefixSet;
    let _store = SnapshotStore::new(LocalPrefixWrapper(FrozenPrefixSet::new())); //^ TARGET(e0277_snapshot_store_local_wrapper)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "mphf",
    frost_compile_fail_probe = "e0277_snapshot_store_mphf_tuple"
))]
pub fn __probe_e0277_snapshot_store_mphf_tuple() {
    use frost::concurrent::SnapshotStore;
    use frost::mphf::{FrozenMphfMap, FrozenMphfSet};
    let _store = SnapshotStore::new((FrozenMphfSet::<u64>::new(), FrozenMphfMap::<u64, u8>::new())); //^ TARGET(e0277_snapshot_store_mphf_tuple)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "succinct",
    frost_compile_fail_probe = "e0277_snapshot_store_option_elias_fano"
))]
pub fn __probe_e0277_snapshot_store_option_elias_fano() {
    use frost::concurrent::SnapshotStore;
    use frost::succinct::FrozenEliasFanoSet;
    let _store = SnapshotStore::new(Some(FrozenEliasFanoSet::<u64>::new())); //^ TARGET(e0277_snapshot_store_option_elias_fano)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_snapshot_store_lpm_rules"
))]
pub fn __probe_e0277_snapshot_store_lpm_rules() {
    use alloc::vec::Vec;
    use frost::concurrent::SnapshotStore;
    use frost::lpm::Ipv4Net;
    let _store = SnapshotStore::new(Vec::<(Ipv4Net, u8)>::new()); //^ TARGET(e0277_snapshot_store_lpm_rules)
}

#[cfg(all(
    feature = "arc-swap-1",
    feature = "lpm",
    frost_compile_fail_probe = "e0277_snapshot_store_ipv4_net"
))]
pub fn __probe_e0277_snapshot_store_ipv4_net(net: frost::lpm::Ipv4Net) {
    use frost::concurrent::SnapshotStore;
    let _store = SnapshotStore::new(net); //^ TARGET(e0277_snapshot_store_ipv4_net)
}

// A downstream wrapper cannot forge the seal on `SnapshotValue`.
#[cfg(all(
    feature = "prefix",
    frost_compile_fail_probe = "e0277_forge_snapshot_value"
))]
mod __probe_e0277_forge_snapshot_value {
    impl frost::SnapshotValue for super::LocalPrefixWrapper {} //^ TARGET(e0277_forge_snapshot_value)
}

// --- 4. Privacy: internal modules and plans stay out of reach --------------

#[cfg(frost_compile_fail_probe = "e0433_root_private")]
pub fn __probe_e0433_root_private() {
    let _ = core::any::type_name::<frost::__private::Item>(); //^ TARGET(e0433_root_private)
}

#[cfg(frost_compile_fail_probe = "e0433_root_sealed")]
pub fn __probe_e0433_root_sealed() {
    let _ = core::any::type_name::<frost::sealed::Item>(); //^ TARGET(e0433_root_sealed)
}

#[cfg(all(feature = "prefix", frost_compile_fail_probe = "e0433_prefix_private"))]
pub fn __probe_e0433_prefix_private() {
    let _ = core::any::type_name::<frost::prefix::__private::String>(); //^ TARGET(e0433_prefix_private)
}

#[cfg(all(feature = "prefix", frost_compile_fail_probe = "e0433_prefix_sealed"))]
pub fn __probe_e0433_prefix_sealed() {
    let _ = core::any::type_name::<frost::prefix::sealed::Item>(); //^ TARGET(e0433_prefix_sealed)
}

#[cfg(all(feature = "mphf", frost_compile_fail_probe = "e0433_mphf_private"))]
pub fn __probe_e0433_mphf_private() {
    let _ = core::any::type_name::<frost::mphf::__private::Item>(); //^ TARGET(e0433_mphf_private)
}

#[cfg(all(feature = "mphf", frost_compile_fail_probe = "e0433_mphf_sealed"))]
pub fn __probe_e0433_mphf_sealed() {
    let _ = core::any::type_name::<frost::mphf::sealed::Item>(); //^ TARGET(e0433_mphf_sealed)
}

#[cfg(all(
    feature = "succinct",
    frost_compile_fail_probe = "e0433_succinct_private"
))]
pub fn __probe_e0433_succinct_private() {
    let _ = core::any::type_name::<frost::succinct::__private::Item>(); //^ TARGET(e0433_succinct_private)
}

#[cfg(all(
    feature = "succinct",
    frost_compile_fail_probe = "e0433_succinct_sealed"
))]
pub fn __probe_e0433_succinct_sealed() {
    let _ = core::any::type_name::<frost::succinct::sealed::Item>(); //^ TARGET(e0433_succinct_sealed)
}

#[cfg(all(feature = "lpm", frost_compile_fail_probe = "e0433_lpm_private"))]
pub fn __probe_e0433_lpm_private() {
    let _ = core::any::type_name::<frost::lpm::__private::Item>(); //^ TARGET(e0433_lpm_private)
}

#[cfg(all(feature = "lpm", frost_compile_fail_probe = "e0433_lpm_sealed"))]
pub fn __probe_e0433_lpm_sealed() {
    let _ = core::any::type_name::<frost::lpm::sealed::Item>(); //^ TARGET(e0433_lpm_sealed)
}

#[cfg(all(feature = "mphf", frost_compile_fail_probe = "e0432_mphf_plan"))]
mod __probe_e0432_mphf_plan {
    #[allow(unused_imports)]
    use frost::mphf::MphfPlan; //^ TARGET(e0432_mphf_plan)
}

// A facade-only crate links neither exotic package by name.
#[cfg(all(
    feature = "prefix",
    frost_compile_fail_probe = "e0433_trie_crate_unlinked"
))]
pub fn __probe_e0433_trie_crate_unlinked() {
    let _ = core::any::type_name::<frost_trie::Prefix>(); //^ TARGET(e0433_trie_crate_unlinked)
}

#[cfg(all(
    feature = "mphf",
    frost_compile_fail_probe = "e0433_mphf_crate_unlinked"
))]
pub fn __probe_e0433_mphf_crate_unlinked() {
    let _ = core::any::type_name::<frost_mphf::Mphf>(); //^ TARGET(e0433_mphf_crate_unlinked)
}

// Each negative activates independently so one diagnostic cannot mask an
// exact capability accidentally added to another type.
#[allow(unused_macros)]
macro_rules! require_bound {
    ($ty:ty, $bound:path) => {
        const _: fn() = || {
            fn require<T: $bound>() {}
            require::<$ty>();
        };
    };
}

#[cfg(feature = "filter")]
mod filter_firewalls {
    #[allow(unused_imports)]
    use frost::filter::{
        FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom, FrozenXor8, FrozenXor16,
    };
    #[allow(unused_imports)]
    use frost::profile::{FrozenMapEngine, FrozenSetEngine};
    #[allow(unused_imports)]
    use frost::read::{BatchContains, SetContains, SetGet, ValueRef};

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_set_contains")]
    require_bound!(FrozenBlockedBloom<u64>, SetContains<u64>);
    //^ TARGET(e0277_filter_blocked_bloom_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_batch_contains")]
    require_bound!(FrozenBlockedBloom<u64>, BatchContains<u64>);
    //^ TARGET(e0277_filter_blocked_bloom_batch_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_set_get")]
    require_bound!(FrozenBlockedBloom<u64>, SetGet<u64>);
    //^ TARGET(e0277_filter_blocked_bloom_set_get)

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_value_ref")]
    require_bound!(FrozenBlockedBloom<u64>, ValueRef<u64>);
    //^ TARGET(e0277_filter_blocked_bloom_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_frozen_set_engine")]
    require_bound!(FrozenBlockedBloom<u64>, FrozenSetEngine);
    //^ TARGET(e0277_filter_blocked_bloom_frozen_set_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_blocked_bloom_frozen_map_engine")]
    require_bound!(FrozenBlockedBloom<u64>, FrozenMapEngine);
    //^ TARGET(e0277_filter_blocked_bloom_frozen_map_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_set_contains")]
    require_bound!(FrozenXor8<u64>, SetContains<u64>);
    //^ TARGET(e0277_filter_xor8_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_batch_contains")]
    require_bound!(FrozenXor8<u64>, BatchContains<u64>);
    //^ TARGET(e0277_filter_xor8_batch_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_set_get")]
    require_bound!(FrozenXor8<u64>, SetGet<u64>);
    //^ TARGET(e0277_filter_xor8_set_get)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_value_ref")]
    require_bound!(FrozenXor8<u64>, ValueRef<u64>);
    //^ TARGET(e0277_filter_xor8_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_frozen_set_engine")]
    require_bound!(FrozenXor8<u64>, FrozenSetEngine);
    //^ TARGET(e0277_filter_xor8_frozen_set_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor8_frozen_map_engine")]
    require_bound!(FrozenXor8<u64>, FrozenMapEngine);
    //^ TARGET(e0277_filter_xor8_frozen_map_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_set_contains")]
    require_bound!(FrozenXor16<u64>, SetContains<u64>);
    //^ TARGET(e0277_filter_xor16_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_batch_contains")]
    require_bound!(FrozenXor16<u64>, BatchContains<u64>);
    //^ TARGET(e0277_filter_xor16_batch_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_set_get")]
    require_bound!(FrozenXor16<u64>, SetGet<u64>);
    //^ TARGET(e0277_filter_xor16_set_get)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_value_ref")]
    require_bound!(FrozenXor16<u64>, ValueRef<u64>);
    //^ TARGET(e0277_filter_xor16_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_frozen_set_engine")]
    require_bound!(FrozenXor16<u64>, FrozenSetEngine);
    //^ TARGET(e0277_filter_xor16_frozen_set_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_xor16_frozen_map_engine")]
    require_bound!(FrozenXor16<u64>, FrozenMapEngine);
    //^ TARGET(e0277_filter_xor16_frozen_map_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_set_contains")]
    require_bound!(FrozenBinaryFuse8<u64>, SetContains<u64>);
    //^ TARGET(e0277_filter_binary_fuse8_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_batch_contains")]
    require_bound!(FrozenBinaryFuse8<u64>, BatchContains<u64>);
    //^ TARGET(e0277_filter_binary_fuse8_batch_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_set_get")]
    require_bound!(FrozenBinaryFuse8<u64>, SetGet<u64>);
    //^ TARGET(e0277_filter_binary_fuse8_set_get)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_value_ref")]
    require_bound!(FrozenBinaryFuse8<u64>, ValueRef<u64>);
    //^ TARGET(e0277_filter_binary_fuse8_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_frozen_set_engine")]
    require_bound!(FrozenBinaryFuse8<u64>, FrozenSetEngine);
    //^ TARGET(e0277_filter_binary_fuse8_frozen_set_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse8_frozen_map_engine")]
    require_bound!(FrozenBinaryFuse8<u64>, FrozenMapEngine);
    //^ TARGET(e0277_filter_binary_fuse8_frozen_map_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_set_contains")]
    require_bound!(FrozenBinaryFuse16<u64>, SetContains<u64>);
    //^ TARGET(e0277_filter_binary_fuse16_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_batch_contains")]
    require_bound!(FrozenBinaryFuse16<u64>, BatchContains<u64>);
    //^ TARGET(e0277_filter_binary_fuse16_batch_contains)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_set_get")]
    require_bound!(FrozenBinaryFuse16<u64>, SetGet<u64>);
    //^ TARGET(e0277_filter_binary_fuse16_set_get)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_value_ref")]
    require_bound!(FrozenBinaryFuse16<u64>, ValueRef<u64>);
    //^ TARGET(e0277_filter_binary_fuse16_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_frozen_set_engine")]
    require_bound!(FrozenBinaryFuse16<u64>, FrozenSetEngine);
    //^ TARGET(e0277_filter_binary_fuse16_frozen_set_engine)

    #[cfg(frost_compile_fail_probe = "e0277_filter_binary_fuse16_frozen_map_engine")]
    require_bound!(FrozenBinaryFuse16<u64>, FrozenMapEngine);
    //^ TARGET(e0277_filter_binary_fuse16_frozen_map_engine)
}

#[cfg(feature = "mphf")]
mod static_function_firewalls {
    #[allow(unused_imports)]
    use frost::mphf::FrozenStaticFunc;
    #[allow(unused_imports)]
    use frost::profile::FrozenMapEngine;
    #[allow(unused_imports)]
    use frost::read::{Entries, LookupRef, SetContains, ValueRef};

    #[cfg(frost_compile_fail_probe = "e0277_static_func_value_ref")]
    require_bound!(FrozenStaticFunc<u64, u8>, ValueRef<u64>);
    //^ TARGET(e0277_static_func_value_ref)

    #[cfg(frost_compile_fail_probe = "e0277_static_func_lookup_ref")]
    require_bound!(FrozenStaticFunc<u64, u8>, LookupRef<u64>);
    //^ TARGET(e0277_static_func_lookup_ref)

    #[cfg(frost_compile_fail_probe = "e0277_static_func_set_contains")]
    require_bound!(FrozenStaticFunc<u64, u8>, SetContains<u64>);
    //^ TARGET(e0277_static_func_set_contains)

    #[cfg(frost_compile_fail_probe = "e0277_static_func_entries")]
    require_bound!(FrozenStaticFunc<u64, u8>, Entries);
    //^ TARGET(e0277_static_func_entries)

    #[cfg(frost_compile_fail_probe = "e0277_static_func_frozen_map_engine")]
    require_bound!(FrozenStaticFunc<u64, u8>, FrozenMapEngine);
    //^ TARGET(e0277_static_func_frozen_map_engine)
}

#[cfg(all(feature = "filter", frost_compile_fail_probe = "e0433_filter_private"))]
pub fn __probe_e0433_filter_private() {
    let _ = core::any::type_name::<frost::filter::__private::Item>();
    //^ TARGET(e0433_filter_private)
}

#[cfg(all(feature = "filter", frost_compile_fail_probe = "e0433_filter_sealed"))]
pub fn __probe_e0433_filter_sealed() {
    let _ = core::any::type_name::<frost::filter::sealed::Item>();
    //^ TARGET(e0433_filter_sealed)
}

#[cfg(all(
    feature = "filter",
    frost_compile_fail_probe = "e0433_filter_crate_unlinked"
))]
pub fn __probe_e0433_filter_crate_unlinked() {
    let _ = core::any::type_name::<frost_filter::FrozenXor8<u64>>();
    //^ TARGET(e0433_filter_crate_unlinked)
}

#[cfg(all(feature = "filter", feature = "alloc"))]
mod prefiltered_firewalls {
    #[allow(unused_imports)]
    use frost::family::{FrozenOrderedMap, FrozenOrderedSet, MutableOrderedMap, MutableOrderedSet};
    #[allow(unused_imports)]
    use frost::filter::Prefiltered;

    #[allow(dead_code)]
    type Filter = frost::filter::FrozenBinaryFuse8<u64>;

    // The shared handle can change the exact set through another owner.
    // This type still supplies the read traits required by the probes.
    #[cfg(feature = "std")]
    #[allow(dead_code)]
    pub struct SharedSet(alloc::sync::Arc<core::sync::atomic::AtomicBool>);

    #[cfg(feature = "std")]
    impl frost::read::ElementType for SharedSet {
        type Item = u64;
    }

    #[cfg(feature = "std")]
    impl frost::read::Elements for SharedSet {
        type Iter<'a> = core::slice::Iter<'a, u64>;

        fn elements(&self) -> Self::Iter<'_> {
            use core::sync::atomic::Ordering;
            let keys: &[u64] = if self.0.load(Ordering::Relaxed) {
                &[1]
            } else {
                &[]
            };
            keys.iter()
        }
    }

    #[cfg(feature = "std")]
    impl frost::read::SetContains<u64> for SharedSet {
        fn contains(&self, query: &u64) -> bool {
            use frost::read::Elements;
            self.elements().any(|key| key == query)
        }
    }

    #[cfg(feature = "std")]
    impl frost::read::MayContain<u64> for SharedSet {
        fn may_contain(&self, query: &u64) -> bool {
            frost::read::SetContains::contains(self, query)
        }

        fn false_positive_bound(&self) -> f64 {
            0.0
        }

        fn exact_len(&self) -> usize {
            usize::from(self.may_contain(&1))
        }
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_set_parts"))]
    pub fn __probe_e0277_prefiltered_mutable_set_parts(
        filter: Filter,
        inner: MutableOrderedSet<u64>,
    ) {
        let _ = Prefiltered::try_from_parts_checked(filter, inner);
        //^ TARGET(e0277_prefiltered_mutable_set_parts)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_map_parts"))]
    pub fn __probe_e0277_prefiltered_mutable_map_parts(
        filter: Filter,
        inner: MutableOrderedMap<u64, u8>,
    ) {
        let _ = Prefiltered::try_from_map_parts_checked(filter, inner);
        //^ TARGET(e0277_prefiltered_mutable_map_parts)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_set_build"))]
    pub fn __probe_e0277_prefiltered_mutable_set_build(inner: MutableOrderedSet<u64>) {
        let _ = Prefiltered::try_build_set(inner, Filter::try_from_keys);
        //^ TARGET(e0277_prefiltered_mutable_set_build)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_map_build"))]
    pub fn __probe_e0277_prefiltered_mutable_map_build(inner: MutableOrderedMap<u64, u8>) {
        let _ = Prefiltered::try_build_map(inner, Filter::try_from_keys);
        //^ TARGET(e0277_prefiltered_mutable_map_build)
    }

    #[cfg(all(
        feature = "std",
        frost_compile_fail_probe = "e0277_prefiltered_shared_set_parts"
    ))]
    pub fn __probe_e0277_prefiltered_shared_set_parts(filter: Filter, inner: SharedSet) {
        let _ = Prefiltered::try_from_parts_checked(filter, inner);
        //^ TARGET(e0277_prefiltered_shared_set_parts)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_set_read"))]
    pub fn __probe_e0277_prefiltered_mutable_set_read(
        pair: &Prefiltered<Filter, MutableOrderedSet<u64>>,
    ) {
        let _ = frost::read::SetContains::contains(pair, &1);
        //^ TARGET(e0277_prefiltered_mutable_set_read)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_mutable_map_read"))]
    pub fn __probe_e0277_prefiltered_mutable_map_read(
        pair: &Prefiltered<Filter, MutableOrderedMap<u64, u8>>,
    ) {
        let _ = frost::read::ValueRef::get_ref(pair, &1);
        //^ TARGET(e0277_prefiltered_mutable_map_read)
    }

    #[cfg(all(
        feature = "std",
        frost_compile_fail_probe = "e0277_prefiltered_shared_set_read"
    ))]
    pub fn __probe_e0277_prefiltered_shared_set_read(pair: &Prefiltered<Filter, SharedSet>) {
        let _ = frost::read::SetContains::contains(pair, &1);
        //^ TARGET(e0277_prefiltered_shared_set_read)
    }

    #[cfg(all(frost_compile_fail_probe = "e0596_prefiltered_inner_mut"))]
    pub fn __probe_e0596_prefiltered_inner_mut(
        pair: &mut Prefiltered<Filter, FrozenOrderedSet<u64>>,
    ) {
        let _: &mut FrozenOrderedSet<u64> = &mut *pair.inner();
        //^ TARGET(e0596_prefiltered_inner_mut)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_deref_mut"))]
    pub fn __probe_e0277_prefiltered_deref_mut() {
        fn require<T: core::ops::DerefMut<Target = FrozenOrderedSet<u64>>>() {}
        require::<Prefiltered<Filter, FrozenOrderedSet<u64>>>();
        //^ TARGET(e0277_prefiltered_deref_mut)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_set_insert"))]
    pub fn __probe_e0277_prefiltered_set_insert() {
        fn require<T: frost::write::SetInsert>() {}
        require::<Prefiltered<Filter, FrozenOrderedSet<u64>>>();
        //^ TARGET(e0277_prefiltered_set_insert)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_set_remove"))]
    pub fn __probe_e0277_prefiltered_set_remove() {
        fn require<T: frost::write::SetRemove<u64>>() {}
        require::<Prefiltered<Filter, FrozenOrderedSet<u64>>>();
        //^ TARGET(e0277_prefiltered_set_remove)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_map_insert"))]
    pub fn __probe_e0277_prefiltered_map_insert() {
        fn require<T: frost::write::MapInsert>() {}
        require::<Prefiltered<Filter, FrozenOrderedMap<u64, u8>>>();
        //^ TARGET(e0277_prefiltered_map_insert)
    }

    #[cfg(all(frost_compile_fail_probe = "e0277_prefiltered_map_remove"))]
    pub fn __probe_e0277_prefiltered_map_remove() {
        fn require<T: frost::write::MapRemove<u64>>() {}
        require::<Prefiltered<Filter, FrozenOrderedMap<u64, u8>>>();
        //^ TARGET(e0277_prefiltered_map_remove)
    }

    #[cfg(all(
        feature = "arc-swap-1",
        frost_compile_fail_probe = "e0277_prefiltered_snapshot_mutable_inner"
    ))]
    pub fn __probe_e0277_prefiltered_snapshot_mutable_inner(
        pair: Prefiltered<Filter, MutableOrderedSet<u64>>,
    ) {
        let _ = frost::concurrent::SnapshotStore::new(pair);
        //^ TARGET(e0277_prefiltered_snapshot_mutable_inner)
    }

    #[cfg(all(
        feature = "arc-swap-1",
        frost_compile_fail_probe = "e0277_prefiltered_snapshot_mutable_filter"
    ))]
    pub fn __probe_e0277_prefiltered_snapshot_mutable_filter(
        pair: Prefiltered<SharedSet, FrozenOrderedSet<u64>>,
    ) {
        let _ = frost::concurrent::SnapshotStore::new(pair);
        //^ TARGET(e0277_prefiltered_snapshot_mutable_filter)
    }

    #[cfg(all(
        feature = "arc-swap-1",
        frost_compile_fail_probe = "e0277_prefiltered_snapshot_shared_inner"
    ))]
    pub fn __probe_e0277_prefiltered_snapshot_shared_inner(pair: Prefiltered<Filter, SharedSet>) {
        let _ = frost::concurrent::SnapshotStore::new(pair);
        //^ TARGET(e0277_prefiltered_snapshot_shared_inner)
    }

    #[cfg(all(
        feature = "arc-swap-1",
        frost_compile_fail_probe = "e0277_prefiltered_snapshot_nested_mutable_inner"
    ))]
    pub fn __probe_e0277_prefiltered_snapshot_nested_mutable_inner(
        pair: Prefiltered<Filter, Prefiltered<Filter, MutableOrderedSet<u64>>>,
    ) {
        let _ = frost::concurrent::SnapshotStore::new(pair);
        //^ TARGET(e0277_prefiltered_snapshot_nested_mutable_inner)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exotic_public_siblings_compile() {
        // The public siblings of the privacy, firewall and admission probes.
        // Each one runs under the feature set that schedules its negatives.
        #[cfg(feature = "prefix")]
        prefix_public_siblings_compile();
        #[cfg(feature = "mphf")]
        mphf_public_siblings_compile();
        #[cfg(feature = "succinct")]
        succinct_public_siblings_compile();
        #[cfg(feature = "lpm")]
        lpm_public_siblings_compile();
        #[cfg(feature = "alloc")]
        frozen_profile_aliases_resolve();
        #[cfg(feature = "arc-swap-1")]
        snapshot_store_publishes_the_frozen_siblings();
        #[cfg(feature = "filter")]
        filter_public_siblings_compile();
        #[cfg(feature = "mphf")]
        static_function_public_sibling_compiles();
        #[cfg(all(feature = "filter", feature = "alloc"))]
        prefiltered_frozen_siblings_compile();
    }

    #[cfg(feature = "filter")]
    fn filter_public_siblings_compile() {
        use alloc::vec;
        use frost::filter::{
            BlockedBloomConfig, FrozenBinaryFuse8, FrozenBinaryFuse16, FrozenBlockedBloom,
            FrozenXor8, FrozenXor16,
        };
        use frost::read::MayContain;

        fn check(filter: &impl MayContain<u64>) {
            assert!(filter.may_contain(&1));
        }

        let config = BlockedBloomConfig::bits_per_key(10).expect("positive budget");
        check(&FrozenBlockedBloom::try_from_keys(vec![1], config).expect("one Bloom key"));
        check(&FrozenXor8::try_from_keys(vec![1]).expect("one XOR8 key"));
        check(&FrozenXor16::try_from_keys(vec![1]).expect("one XOR16 key"));
        check(&FrozenBinaryFuse8::try_from_keys(vec![1]).expect("one Binary Fuse 8 key"));
        check(&FrozenBinaryFuse16::try_from_keys(vec![1]).expect("one Binary Fuse 16 key"));
    }

    #[cfg(feature = "mphf")]
    fn static_function_public_sibling_compiles() {
        use alloc::vec;
        use frost::mphf::FrozenStaticFunc;
        use frost::read::StaticFunction;

        let built = FrozenStaticFunc::try_from_entries(vec![(1_u64, 2_u8)])
            .expect("one static-function key");
        let function: &dyn StaticFunction<u64, Value = u8> = &built;
        assert_eq!(*function.eval_unchecked_member(&1), 2);
    }

    #[cfg(all(feature = "filter", feature = "alloc"))]
    fn prefiltered_frozen_siblings_compile() {
        use alloc::vec;
        use frost::family::{MutableOrderedMap, MutableOrderedSet};
        use frost::filter::{FrozenBinaryFuse8, Prefiltered};
        use frost::profile::{FrozenMapEngine, FrozenSet, FrozenSetEngine};
        use frost::read::{
            BatchContains, BatchValueRef, Entries, LookupRef, SetContains, SetGet, ValueRef,
        };

        fn set_engine(_: &impl FrozenSetEngine) {}
        fn map_engine(_: &impl FrozenMapEngine) {}

        let mut set = MutableOrderedSet::new();
        set.insert(1_u64);
        let set: FrozenSet<u64> = set.freeze();
        set_engine(&set);
        let mut map = MutableOrderedMap::new();
        map.insert(1_u64, 2_u8);
        let map = map.freeze();
        map_engine(&map);

        let filter = FrozenBinaryFuse8::try_from_keys(vec![1_u64]).expect("one filter key");
        let checked_set = Prefiltered::try_from_parts_checked(filter.clone(), set.clone())
            .expect("filter covers the exact set");
        let checked_map = Prefiltered::try_from_map_parts_checked(filter, map.clone())
            .expect("filter covers the exact map");
        let built_set = Prefiltered::try_build_set(set, FrozenBinaryFuse8::try_from_keys)
            .expect("build a filter for the frozen set");
        let built_map = Prefiltered::try_build_map(map, FrozenBinaryFuse8::try_from_keys)
            .expect("build a filter for the frozen map");

        for set in [&checked_set, &built_set] {
            assert_eq!(SetGet::get(set, &1), Some(&1));
            let mut out = [false, true];
            BatchContains::contains_batch(set, &[1, 9], &mut out);
            assert_eq!(out, [true, false]);
            assert!(!SetContains::contains(set, &9));
        }
        for map in [&checked_map, &built_map] {
            assert_eq!(ValueRef::get_ref(map, &1), Some(&2));
            assert_eq!(LookupRef::get_key_value(map, &1), Some((&1, &2)));
            assert_eq!(Entries::entries(map).next(), Some((&1, &2)));
            let mut out = [None, Some(&0)];
            BatchValueRef::get_ref_batch(map, &[&1, &9], &mut out);
            assert_eq!(out, [Some(&2), None]);
        }

        #[cfg(feature = "arc-swap-1")]
        {
            use frost::concurrent::SnapshotStore;

            let store = SnapshotStore::new(checked_set);
            assert!(SetContains::contains(&*store.load(), &1));
            let nested = Prefiltered::try_build_set(built_set, FrozenBinaryFuse8::try_from_keys)
                .expect("recursively frozen collection");
            assert!(SetContains::contains(
                &*SnapshotStore::new(nested).load(),
                &1
            ));
            assert_eq!(
                ValueRef::get_ref(&*SnapshotStore::new(built_map).load(), &1),
                Some(&2)
            );
        }
    }

    /// Siblings of the `frost::prefix` privacy and crate-unlinked probes.
    #[cfg(feature = "prefix")]
    fn prefix_public_siblings_compile() {
        use alloc::string::String;
        use frost::prefix::{FrozenPrefixMap, FrozenPrefixSet};
        use frost::profile::{Prefix, SetProfile};

        let set: FrozenPrefixSet<String> = [String::from("urn:a"), String::from("urn:a:b")]
            .into_iter()
            .collect();
        assert!(set.contains("urn:a:b"));
        let urns: FrozenPrefixSet<super::Urn> =
            [super::Urn(String::from("urn:x"))].into_iter().collect();
        assert!(urns.contains("urn:x"));
        let map: FrozenPrefixMap<String, u8> = [(String::from("k"), 1_u8)].into_iter().collect();
        assert_eq!(map.get("k"), Some(&1));
        let wrapper = super::LocalPrefixWrapper(set);
        assert_eq!(wrapper.0.len(), 2);

        fn set_profile<P: SetProfile<String>>() {}
        set_profile::<Prefix>();
    }

    /// Siblings of the `frost::mphf` privacy and plan probes.
    #[cfg(feature = "mphf")]
    fn mphf_public_siblings_compile() {
        use alloc::vec;
        use frost::mphf::{FrozenMphfMap, FrozenMphfSet, MphfIndex};

        let Ok(set) = FrozenMphfSet::try_from_unique(vec![1_u64, 5, 9]) else {
            panic!("three distinct keys build an index");
        };
        assert!(set.contains(&5));
        let index: &MphfIndex = set.index();
        let _ = index;
        let Ok(map) = FrozenMphfMap::try_from_unique_entries(vec![(1_u64, 7_u8)]) else {
            panic!("one entry builds an index");
        };
        assert_eq!(map.get(&1), Some(&7));
    }

    /// Siblings of the `frost::succinct` privacy probes.
    #[cfg(feature = "succinct")]
    fn succinct_public_siblings_compile() {
        use alloc::vec;
        use frost::succinct::{FrozenEliasFanoMap, FrozenEliasFanoSet, FrozenRankSelectBitSet};

        let set: FrozenEliasFanoSet<u64> = [1_u64, 4, 9].into_iter().collect();
        assert!(set.contains(&4));
        let map: FrozenEliasFanoMap<u64, u8> = [(2_u64, 3_u8)].into_iter().collect();
        assert_eq!(map.len(), 1);
        let Ok(bits) = FrozenRankSelectBitSet::try_from_words(128, vec![0b101]) else {
            panic!("128 bits fit the universe");
        };
        assert!(bits.contains(2));
        assert_eq!(bits.rank1(3), 2);
    }

    /// Siblings of the LPM firewall: network-prefix queries and named address
    /// queries compile.
    #[cfg(feature = "lpm")]
    fn lpm_public_siblings_compile() {
        use alloc::vec;
        use core::net::{Ipv4Addr, Ipv6Addr};
        use frost::lpm::{FrozenLpmMap, FrozenLpmSet, Ipv4Net, Ipv6Net};
        use frost::read::{SetContains, ValueRef};

        fn set_contains<Q, T: SetContains<Q>>(_: &T) {}
        fn value_ref<Q, T: ValueRef<Q>>(_: &T) {}

        let Ok(net) = Ipv4Net::new(Ipv4Addr::new(10, 0, 0, 0), 8) else {
            panic!("10.0.0.0/8 is canonical");
        };
        let Ok(map) = FrozenLpmMap::try_from_entries(vec![(net, 7_u8)]) else {
            panic!("one rule fits the table");
        };
        set_contains::<Ipv4Net, _>(&map);
        value_ref::<Ipv4Net, _>(&map);
        assert!(SetContains::contains(&map, &net));
        assert!(map.contains_addr(&Ipv4Addr::new(10, 1, 2, 3)));
        assert!(!map.contains_addr(&Ipv4Addr::new(11, 0, 0, 1)));

        let Ok(net6) = Ipv6Net::new(Ipv6Addr::LOCALHOST, 128) else {
            panic!("::1/128 is canonical");
        };
        let Ok(set) = FrozenLpmSet::try_from_prefixes(vec![net6]) else {
            panic!("one prefix fits the table");
        };
        set_contains::<Ipv6Net, _>(&set);
        assert!(set.contains_addr(&Ipv6Addr::LOCALHOST));
    }

    /// Siblings of the frozen-only firewalls: every `Frozen*` alias the exotic
    /// profiles provide resolves.
    #[cfg(feature = "alloc")]
    fn frozen_profile_aliases_resolve() {
        #[cfg(feature = "prefix")]
        {
            use alloc::string::String;
            use frost::profile::{FrozenMap, FrozenSet, Prefix};
            let set: FrozenSet<String, Prefix> = [String::from("a")].into_iter().collect();
            assert!(set.contains("a"));
            let map: FrozenMap<String, u8, Prefix> =
                [(String::from("a"), 1_u8)].into_iter().collect();
            assert_eq!(map.get("a"), Some(&1));
        }
        #[cfg(feature = "mphf")]
        {
            use frost::profile::{FrozenMap, FrozenSet, Mphf};
            let set: Option<FrozenSet<u64, Mphf>> = None;
            let map: Option<FrozenMap<u64, u8, Mphf>> = None;
            assert!(set.is_none() && map.is_none());
        }
        #[cfg(feature = "succinct")]
        {
            use frost::profile::{EliasFano, FrozenMap, FrozenSet};
            let set: FrozenSet<u64, EliasFano> = [3_u64].into_iter().collect();
            assert!(set.contains(&3));
            let map: Option<FrozenMap<u64, u8, EliasFano>> = None;
            assert!(map.is_none());
        }
    }

    /// Publishing siblings of the `SnapshotStore` admission probes.
    #[cfg(feature = "arc-swap-1")]
    fn snapshot_store_publishes_the_frozen_siblings() {
        use frost::concurrent::SnapshotStore;

        // A mutable set is rejected; its frozen form publishes.
        let mut mutable = frost::profile::MutableSet::<u32>::new();
        mutable.insert(3);
        let sets = SnapshotStore::new(mutable.freeze());
        assert!(sets.load().contains(&3));

        #[cfg(feature = "prefix")]
        {
            use alloc::string::String;
            use frost::prefix::FrozenPrefixSet;
            // A vector and a local wrapper are rejected; one frozen trie publishes.
            let set: FrozenPrefixSet<String> = [String::from("a")].into_iter().collect();
            let wrapper = super::LocalPrefixWrapper(set);
            let store = SnapshotStore::new(wrapper.0);
            assert!(store.load().contains("a"));
        }
        #[cfg(feature = "mphf")]
        {
            use alloc::vec;
            use frost::mphf::{FrozenMphfMap, FrozenMphfSet};
            // A tuple is rejected; each frozen component publishes.
            let Ok(map) = FrozenMphfMap::try_from_unique_entries(vec![(4_u64, 2_u8)]) else {
                panic!("one entry builds an index");
            };
            let maps = SnapshotStore::new(map);
            assert_eq!(maps.load().get(&4), Some(&2));
            let sets = SnapshotStore::new(FrozenMphfSet::<u64>::new());
            assert!(sets.load().is_empty());
        }
        #[cfg(feature = "succinct")]
        {
            use alloc::vec;
            use frost::succinct::{FrozenEliasFanoSet, FrozenRankSelectBitSet};
            // An `Option` is rejected; the frozen set publishes.
            let set: FrozenEliasFanoSet<u64> = [7_u64].into_iter().collect();
            let sets = SnapshotStore::new(set);
            assert!(sets.load().contains(&7));
            let Ok(bits) = FrozenRankSelectBitSet::try_from_words(64, vec![1]) else {
                panic!("64 bits fit the universe");
            };
            let bit_sets = SnapshotStore::new(bits);
            assert!(bit_sets.load().contains(0));
        }
        #[cfg(feature = "lpm")]
        {
            use alloc::vec;
            use core::net::Ipv4Addr;
            use frost::lpm::{FrozenLpmMap, Ipv4Net};
            // The rule list and a bare prefix are rejected; the built table publishes.
            let Ok(net) = Ipv4Net::new(Ipv4Addr::new(192, 168, 0, 0), 16) else {
                panic!("192.168.0.0/16 is canonical");
            };
            let Ok(map) = FrozenLpmMap::try_from_entries(vec![(net, 1_u8)]) else {
                panic!("one rule fits the table");
            };
            let tables = SnapshotStore::new(map);
            assert!(tables.load().contains_addr(&Ipv4Addr::new(192, 168, 1, 1)));
        }
    }
}
