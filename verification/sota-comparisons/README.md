# Isolated collection comparisons

This package compares exact Frost lookups with standard-library controls in one
executable. It uses the repository's shared deterministic workloads. All
constructors and exact answer checks run before timing.

| Case stem | Frost collection | Control | Queries |
| --- | --- | --- | --- |
| `int_set` | `FrozenIntSet<u64>` | `HashSet<u64>` | Membership on 1,000 random keys |
| `prefix_set` | `FrozenPrefixSet<String>` | `BTreeSet<String>` | Exact borrowed string membership on hierarchical URNs |
| `mphf_map` | `FrozenMphfMap<u64, usize>` | `HashMap<u64, usize>` | Exact value lookup on 1,000 random keys |
| `elias_fano_set` | `FrozenEliasFanoSet<u64>` | Sorted `Vec<u64>` binary search | Membership on the monotone gap-16 workload |
| `lpm_map` | `FrozenLpmMap<Ipv4Net, u32>` | `BTreeMap` probing masked prefixes from longest to shortest | Matched network, prefix length and next hop on the overlapping IPv4 workload with the default route removed |

Each case has `.warm` and `.cold` modes. The set and map membership fixtures
interleave present and absent queries. The LPM fixture keeps its supplied
overlap and miss mix. Every round runs Frost, control, control, Frost. Each
engine sees the same query sequence in a given mode.

```sh
make bench-sota FROST_BENCH_LIST=1
make bench-sota AB_ROUNDS=5 FROST_BENCH_FILTER=mphf_map.warm
make perf-ab AB_ROUNDS=5 FROST_BENCH_FILTER=lpm_map.cold FROST_BENCH_LLC_BYTES=33554432
make bench-callgrind CALLGRIND_BENCH=ordered_sets
```

Set `FROST_BENCH_LLC_BYTES` to the measured or documented LLC byte size of the
host that will run the benchmark. The Linux probe reads CPU 0's data or unified
cache information. The macOS probe uses `hw.l3cachesize` when available. An
operator override is recorded as such. Warm runs use the entire query sequence
and warm each engine before each sample. Cold runs use the first 32 queries,
evict outside the timer before each query, and sum the individual lookup
durations. The eviction buffer is at least twice the supplied or detected LLC
size. Cold samples include per-query timer overhead. Choose comparable hosts
and cache settings before comparing receipts.

An explicit cold-only filter fails when there is no known LLC size. A mixed run
records a `skip` row for each unmeasured cold case. `perf-ab` pins Linux runs to
CPU 0 when `taskset` is present. It reports unpinned execution on macOS and
Linux hosts without `taskset`. `bench-callgrind` puts native Callgrind output in
`target/callgrind` by default. It requires Valgrind and enables cache simulation.

Stdout uses tab-separated records. Listing mode emits only
`case <name> <timing>` rows. A timed run emits `meta <key> <value>` rows followed
by `sample <case> <round> <position> <engine> <query_count> <elapsed_ns>` or
`skip <case> <reason>`. Host details use `unknown` where unavailable. Retain the
raw output for each host. Listings and local smoke runs carry no cross-host
calibration claim.

## Adding an optional comparator

The offline default depends directly on only the local `frost-collections`
and `frost-test-support` path packages. This directory has its own Cargo
workspace and lockfile. A separately authorized comparison with a candidate
from `5.4 of the exotic-structure design can add a comparator adapter with the
same query and result types. Keep its optional dependency and lockfile changes
inside this isolated workspace. Register its cases and use the same exact
answer check and paired schedule. The root workspace manifests and normal
library graph stay independent of those comparators.
