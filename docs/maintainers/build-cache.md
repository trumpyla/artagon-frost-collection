---
id: FROST-DOC-MAINTAINER-BUILD-CACHE
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---

# Build caching and build-time measurements

Frost integrates [kache](https://github.com/kunobi-ninja/kache) (2.3.1 or
compatible) as an optional Rust compiler wrapper across the root `Makefile` and
git worktrees while keeping optional tooling outside Cargo's dependency graph
([CRATES.md](../../CRATES.md) `CR-DEP-3`).

## Automatic Makefile integration and opt-out controls

The root `Makefile` controls `kache` through `FROST_KACHE` (default `auto`) and
`KACHE` (default `kache`):

| Setting | Behavior |
| --- | --- |
| `FROST_KACHE=auto` (default) | Exports `RUSTC_WRAPPER=<resolved kache>` when `kache` is on `PATH` and neither `RUSTC_WRAPPER` nor `KACHE_DISABLED` is set. Degrades cleanly to plain `rustc` when `kache` is absent. |
| `FROST_KACHE=1` (`on`, `true`) | Requires `kache` on `PATH` (fails loudly if absent), clears `KACHE_DISABLED`, and exports `RUSTC_WRAPPER`. |
| `FROST_KACHE=0` (`off`, `false`) | Disables caching by exporting `RUSTC_WRAPPER=` (empty, overriding `~/.cargo/config.toml`) and `KACHE_DISABLED=1`. |

Because `Makefile` exports `RUSTC_WRAPPER`, standard workspace builds (`build`,
`clippy`, `docs`, `test`, `test-examples`, `zero-alloc`, `temporal`, `profiles`,
`features`, `examples`, `integers`, `package`, `embedded`, `doctest-codes`,
`bounded`, `loom`, `nextest`, `mutants`, `fuzz-check`, `catalog`,
`catalog-inventory`, `integer-ab`) and helper scripts (`compile-fail-check`,
`test-group`, `bench-profile`) all inherit `kache` automatically when installed.

Specialized instrumentation and solver lanes intentionally bypass `kache`
(`RUSTC_WRAPPER= KACHE_DISABLED=1`) so custom compiler drivers and coverage
source-path mappings stay unperturbed: `miri`, `miri-survey`, `kani`,
`coverage`, `coverage-gate`, `coverage-branch`, and `fuzz-smoke`.

### Direct Cargo invocations

Frost intentionally does **not** commit `build.rustc-wrapper = "kache"` in
`.cargo/config.toml`, because Cargo fails immediately on hosts and CI runners
where `kache` is not installed. To enable `kache` for direct `cargo` commands
and IDE builds outside `make`, configure your host Cargo config once:

```sh
brew install artagon/aitools/kache
kache init --no-service --no-shell
kache doctor
```

## Worktree and `git coworktree` sharing design

Normal `make` builds and `make build-cached` use `kache`'s **shared host store**
(`~/Library/Caches/kache` on macOS, `${XDG_CACHE_HOME:-~/.cache}/kache` on
Linux) rather than a per-worktree store:

- **Single shared CAS store and daemon:** Every git worktree, isolated
  verification package (`verification/catalog`, `crates/*/verification/*`,
  `crates/frost-integer/fuzz`), `make` target, and direct `cargo` invocation
  shares one BLAKE3 content-addressed blob store, SQLite WAL index, single-flight
  in-flight compilation deduplicator, and CPU permit scheduler. On macOS, the
  host socket path (`~/Library/Caches/kache/ipc/d.sock`) stays well below the
  104-byte `AF_UNIX` `sun_path` limit that deep worktree-local store paths
  exceed.
- **Per-worktree `target/` (not shared `CARGO_TARGET_DIR`):** Each worktree
  keeps its own `target/` directory so parallel worktrees never serialize on
  Cargo's `.cargo-lock`, thrash fingerprints across branches, or collide on
  `target/coverage/`, `target/package-check/`, or `target/kache-bench/active/`.
  On APFS, `kache` restores cached artifacts and seeds fresh worktree targets
  (`seed_new_targets` and `auto_share_target_files`) via zero-copy reflinks
  (`clonefile`), keeping private physical disk usage near zero while preserving
  full worktree isolation.
- **No manual `RUSTFLAGS=--remap-path-prefix`:** `kache` canonicalizes workspace
  source paths internally for cross-worktree cache hits. Leaving `RUSTFLAGS` and
  `CARGO_ENCODED_RUSTFLAGS` unset preserves `make coverage-gate`'s exact-ratchet
  scope condition (`CRATES.md` `CR-COV-2`).
- **Worktree hygiene (`.worktreeinclude` and cleanup):** Never list `target/`,
  `**/target/`, or `.frost-kache/` in `.worktreeinclude`. CoW-cloning live
  `target/` directories copies active lockfiles and stale build-script paths,
  and cloning a live SQLite WAL/socket cache directory risks corruption. Run
  `kache clean --orphans --dry-run` (or rely on `kache`'s automatic orphan
  cleanup) to reclaim tracked target directories after worktrees are deleted.
  `/.frost-kache/` remains in `.gitignore` and `.ckignore` only so legacy
  per-worktree stores stay untracked.

## Explicit cached build (`make build-cached`)

Run `make build-cached` to require `kache` explicitly and build the
`frost-collections` library with its default features plus `int-set` (or set
`FROST_BUILD_WORKLOAD=catalog` for the isolated verification catalog, using
`CATALOG_TARGET_DIR` / `target/catalog` by default). The build uses the shared
host store (honoring caller `KACHE_CACHE_DIR` / `KACHE_CONFIG` if set), defaults
`KACHE_LOCAL_ONLY=1` unless overridden, and fails loudly if `kache` is not
installed (`CR-MAKE-3`).

## Measure a rebuild (`make bench-build-cache`)

1. Populate Cargo's registry cache by running the build once.
2. Stop competing builds and workloads.
3. Run `make bench-build-cache`. For the catalog, run
   `FROST_BUILD_WORKLOAD=catalog make bench-build-cache`.

Unlike normal builds, `make bench-build-cache` intentionally clears inherited
`KACHE_*` variables, loads [the isolated benchmark policy](../../.config/kache.toml)
(`local_only = true`, `seed_new_targets = false`,
`auto_share_target_files = false`, `auto_clean_orphaned_targets = false`,
`daemon_idle_timeout_secs = 60`), and allocates an empty compiler store per
round under `target/kache-bench/` so host cache state never contaminates
plain/cold/warm timings.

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
