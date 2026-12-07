# Build caching and build-time measurements

Run `make build-cached` to build the `frost-collections` library with its default
features plus `int-set`. Cargo uses the workspace lockfile and pinned toolchain.
Set `FROST_BUILD_WORKLOAD=catalog` to build the isolated verification catalog
and its own lockfile. Both workloads use the development profile.

These targets use [kache](https://github.com/kunobi-ninja/kache) as the Rust
compiler wrapper. Use kache 2.3.1 or a compatible version with its matching
engine on PATH. No installation step changes Cargo configuration. The build uses
`target/frost-kache/cargo/` for Cargo outputs and the Git-ignored
`.frost-kache/` for its compiler store and runtime state. `make clean` can
remove the Cargo outputs while keeping cached compilations for the next build.
It starts an isolated wrapper environment, disables the host config layer and
loads [the local policy](../../.config/kache.toml) by absolute path. The policy
keeps compiler artifacts local and disables automatic target cleanup and seeding.
Cargo may fetch missing dependencies under its normal settings.

On a host that permits local sockets, kache may start a private daemon. It can
outlive the build and exits after 60 seconds of idle time. A cache hit can also
come from kache's local engine. No login service needs to be installed.

## Measure a rebuild

1. Populate Cargo's registry cache by running the build once.
2. Stop competing builds and workloads.
3. Run `make bench-build-cache`. For the catalog, run
   `FROST_BUILD_WORKLOAD=catalog make bench-build-cache`.

Install [Hyperfine](https://github.com/sharkdp/hyperfine) and jq for the
measurement. The command runs Cargo offline. It prints a unique report
directory under `target/kache-bench/`. Set `FROST_BUILD_BENCH_ROUNDS=5` to
collect five samples per condition. The default is two rounds.

The driver acquires `target/kache-bench/active/` before timing. A second
invocation in this checkout exits while the guard is present. The guard
contains its owner's process ID in the filename. After a crash, check that
the process exited and that no benchmark command is still active before
removing the stale marker and its directory. Other build tools and checkouts
can still compete for CPU time.

| Condition | Compiler | Starting state |
| --- | --- | --- |
| Plain | rustc | Empty Cargo output directories, compiler wrapper disabled |
| Cold | kache and rustc | Empty Cargo output directories and empty kache store |
| Warm | kache and rustc | Empty Cargo output directories; same round's cold build populated the store |

Every invocation uses separate fresh target and build directories, the same
build options and `CARGO_INCREMENTAL=0`. The script alternates the plain build
before and after the cold/warm pair. “Cold” refers to the compiler store;
filesystem pages, the toolchain and Cargo's registry cache can be warm.
Hyperfine times the Cargo process. Preparing and removing its output directory
happens outside the measured interval.

Use `environment.txt` to identify the revision, dirty paths, lockfile, compiler,
host, flags and tool versions. Each condition has raw Hyperfine JSON and a build
log. Cached conditions also retain compiler events and a count by outcome.
A warm build must record a local hit. Inspect misses and passthroughs before
drawing a conclusion. Report the distribution of build times and the scope
measured. Library throughput has a separate [benchmark method](benchmarks.md).

Successful samples remove their disposable Cargo outputs. The report keeps
each round's compiler store and state along with the evidence. Failed samples
also keep partial Cargo outputs. After the private daemon exits, remove an
individual report directory to reclaim its space. The November catalog run
used 84 MiB for two rounds. See the
[facade measurements](../../verification/archive/build-cache/2026-11-29-facade/README.md)
and [catalog measurements](../../verification/archive/build-cache/2026-11-29-catalog/README.md).

The host may already select kache in Cargo configuration. The plain control
explicitly disables both compiler wrappers. A second ordinary Cargo build in
the same output directory usually skips fresh targets and measures a different
workload. The optional targets do not impose a timing threshold.
