# Facade compiler-cache measurements, 2026-11-29

The measured command was `CARGO_NET_OFFLINE=true FROST_BUILD_WORKLOAD=facade make bench-build-cache`.
Each sample built the supported library using
`cargo build --locked --lib -p frost-collections --features int-set --offline`.
The dev build included the default features and the typed integer profile.
The sequence was plain, cold, warm, cold, warm, plain. Each sample had fresh
Cargo target and build directories. Each round had an empty compiler store
for the cold build and reused that store for its warm build.

| Round | Plain rustc | Cold kache | Warm kache | Warm events |
| --- | ---: | ---: | ---: | --- |
| 1 | 7.007 s | 15.761 s | 3.950 s | 20 local hits, 3 passthroughs |
| 2 | 5.660 s | 12.085 s | 4.581 s | 20 local hits, 3 passthroughs |

Each cold fill recorded 20 misses and six passthroughs. The warm stores
reduced elapsed time on this host. Each cold fill took more than twice the
plain time. Evaluate builds per cache fill before enabling caching by default.
Two rounds characterize this run only.

The [six Hyperfine reports](timings.json) retain every observation from the
guarded run. The [compiler event counts](cache-events.json) cover every cached
build. A separate facade run overlapped our first experiment. Its
[timings](contended-timings.json) and [cache events](contended-cache-events.json)
are retained separately. The table uses the subsequent guarded run.

Host: Darwin arm64, rustc and Cargo 1.99.1, kache 2.3.1, Hyperfine 2.0.0.
CPU affinity and the operating system's file cache were uncontrolled.
The source was the local review tree based on
`3313025926d9bc78e429e130e53ab28e4f94aeb6`, including the revised integer
kernel. The workspace lockfile Git blob was
`f417c535be9cbf5b9c3c9f49c8f6d6901a8cafd0`.
The compiler wrapper and Cargo incremental compilation were disabled for the
plain control. All conditions used fresh Cargo outputs and incremental was
disabled throughout. See the [build guide](../../../docs/maintainers/build-cache.md).

