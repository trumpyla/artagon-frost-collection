## Purpose

Define canonical bit-prefix types, hierarchical `no_std + alloc` longest-prefix-match sets and maps, address-vs-prefix compile-time firewalls, optional `ipnet-2`/`cidr-0_3` interop, batch LPM lookups, and verified flattening into disjoint interval collections.

## ADDED Requirements

### Requirement: Canonical BitPrefix masking and hierarchical LPM queries
Under `frost-interval/lpm` (`no_std + alloc`, zero required external deps), `Ipv4Net`, `Ipv6Net`, and `BitNet<W>` SHALL reject invalid prefix lengths (`> W::BITS`) and non-zero host bits in `new()` while offering `new_masked()`. `FrozenLpmMap<P, T>` and `FrozenLpmSet<P>` SHALL support zero-alloc `longest_match`, `exact_match`, `all_matches`, `subnets`, `supernets`, and `BatchLpm` with last-value duplicate rules.

#### Scenario: IPv4, IPv6, and BitNet hierarchies, unstored queries, duplicates, and batch preflight
- GIVEN empty and overlapping IPv4 (`/0`..`/32`), IPv6 (`/0`, `/127`, `/128`), and exhaustive 4-bit `BitNet` rules, invalid prefix lengths (`33`/`129`), non-canonical host bits (`10.1.2.3/8`), duplicate prefixes, unstored query `10.0.0.0/8` above stored `10.1.2.3/32`, first/last boundary addresses, and unmatched addresses
- WHEN `new`, `new_masked`, `longest_match`, `exact_match`, `all_matches`, `subnets`, `supernets`, and `longest_match_batch` run
- THEN `new` rejects invalid lengths/host bits, `new_masked` masks cleanly, `longest_match` matches a linear max-prefix oracle, `exact_match`/`all_matches`/`subnets`/`supernets` match independent linear equality and prefix-containment oracles (including ordering and unstored `10.0.0.0/8` yielding `10.1.2.3/32`) with zero allocs, and batch mismatch panics pre-write

### Requirement: Address-vs-prefix E0277 firewall and SnapshotValue
`FrozenLpmSet<P>` SHALL implement `SetContains<P>` for exact prefix membership and `contains_addr(&P::Addr)` for LPM coverage, while both `FrozenLpmSet<P>` and `FrozenLpmMap<P, T>` SHALL implement `SnapshotValue` and MUST fail `E0277` when bounded by `SetContains<Ipv4Addr>` or `ValueRef<Ipv4Addr>`.

#### Scenario: LPM exact-prefix SetContains passes while address-trait bounds fail E0277
- GIVEN `FrozenLpmSet<Ipv4Net>` and `FrozenLpmMap<Ipv4Net, u32>` published to `SnapshotStore::new`, plus compile-fail probes against `SetContains<Ipv4Addr>` and `ValueRef<Ipv4Addr>`
- WHEN queried via `SetContains<Ipv4Net>` / `contains_addr`, published, and compiled
- THEN exact-prefix membership and `SnapshotValue` pass while both `Ipv4Addr` trait bounds fail with `E0277`

### Requirement: Verified LPM-to-FrozenIntervalMap compilation parity against independent oracle
Under `lpm` and `interval`, `FrozenLpmMap::compile_to_interval_map()` (`T: Clone + Eq`) SHALL produce a canonical coalesced disjoint `FrozenIntervalMap<P::Addr, T>` whose `get(&addr)` equals `longest_match(&addr).map(|(_, v)| v)` and an independent linear max-prefix oracle for every address; `FrozenLpmSet::compile_to_interval_set()` SHALL match `contains_addr(&addr)`.

#### Scenario: Compiled interval map agrees with LPM and linear oracle across IPv4/IPv6 hierarchies
- GIVEN 10,000 randomized overlapping IPv4 and 1,000 IPv6 CIDR rules with distinct parent/child payloads, `/0` defaults, `/32`/`/128` host overrides, and adjacent equal subnets
- WHEN `compile_to_interval_map()` and `compile_to_interval_set()` execute and are probed on boundary, unmatched, and random addresses
- THEN both `FrozenLpmMap` and compiled `FrozenIntervalMap` achieve 100% parity with an independent linear max-prefix oracle and adjacent equal intervals are canonically coalesced

### Requirement: Optional off-by-default ipnet-2 and cidr-0_3 value-type interop
Enabling optional `ipnet-2` SHALL expose `TryFrom<ipnet::Ipv{4,6}Net>` rejecting non-zero host bits plus explicit `from_ipnet_masked` and `From` back to `ipnet`; enabling optional `cidr-0_3` (with `cidr/no_unsafe` `#![forbid(unsafe_code)]`) SHALL expose infallible `From` round-trips. Neither feature SHALL be enabled by `lpm` alone.

#### Scenario: ipnet-2 host-bit rejection and cidr-0_3 no_unsafe round-trip interop
- GIVEN `lpm,ipnet-2` and `lpm,cidr-0_3` builds with canonical and non-canonical `ipnet::Ipv4Net` values and `cidr::Ipv4Cidr`/`Ipv6Cidr` values
- WHEN `TryFrom`, `from_ipnet_masked`, and `From` conversions execute
- THEN `ipnet-2` `TryFrom` rejects non-zero host bits while `from_ipnet_masked` masks cleanly, `cidr-0_3` round-trips infallibly under `cidr/no_unsafe`, and `lpm` alone pulls neither crate
