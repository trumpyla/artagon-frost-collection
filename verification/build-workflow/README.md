# Linux `kache` transfer experiment and `samply` profiling receipts (`frost-q5l`)

This directory specifies the Linux `x86_64` transfer-inclusive `kache` A/B
experiment and the separate macOS/Linux `samply` profiling receipt contract
required by [ADR-0018](../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md)
before any production [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)
caching change is proposed.

## Honest evidence boundary

Local macOS (`aarch64-apple-darwin`) local-store `kache` benchmarks do not
measure GitHub Actions cache upload, cache restore, runner startup, or Linux
`x86_64` compilation behavior. Production `.github/workflows/ci.yml` remains
untouched until a trusted manual run of
[`.github/workflows/kache-experiment.yml`](../../.github/workflows/kache-experiment.yml)
records transfer-inclusive evidence on `ubuntu-24.04` (`x86_64-unknown-linux-gnu`).

| Evidence lane | Local macOS `aarch64-apple-darwin` | Linux `x86_64-unknown-linux-gnu` CI |
| --- | --- | --- |
| `kache` local store | Historical fresh-target local comparison archived | Transfer-inclusive cold/save/restore/warm timing: **not checked** |
| `samply` `0.13.1` live profile | Wrapper + gzip/JSON/redaction tests verified; live capture: **not checked** | Perf permissions + live capture: **not checked** |

## Linux `kache` transfer-inclusive A/B experiment

- **Workflow**: [`.github/workflows/kache-experiment.yml`](../../.github/workflows/kache-experiment.yml)
  (`workflow_dispatch` only, `ubuntu-24.04`, `permissions: contents: read, actions: read`).
- **Driver**: [`scripts/kache-ci-experiment.sh`](../../scripts/kache-ci-experiment.sh).
- **Policy & pinned checksums**: [`kache-experiment-policy.json`](kache-experiment-policy.json).
- **Pinned toolchain & tool**: Rust `1.99.1`, `kache` `v2.3.1`
  (`kache-x86_64-unknown-linux-musl.tar.gz`, SHA-256
  `6f1ff3f9faf5a9bb0e38501c5bfe9ab5b4a980834f1c835d09ad5b0fdf9b6ab9`).
- **Workloads**:
  1. `canary`: `cargo +1.99.1 build --offline --locked --lib -p frost-collections --features int-set`.
  2. `host-ci`: `make check && make profiles && make examples` (exact production host sequence).
- **Three arms across at least 5 alternating paired rounds**:
  1. **Plain (`P`)**: prefetched locked deps, `RUSTC_WRAPPER=`, `KACHE_DISABLED=1`, `CARGO_INCREMENTAL=0`, fresh target dir.
  2. **Cold fill + save (`M`)**: empty `kache` store with `.config/kache.toml`, separate runtime dir (excluded from cache), requires `cold_misses > 0`, stops/flushes daemon, saves store via pinned `actions/cache/save` under a unique non-fallback key, records save duration and cache-service size.
  3. **Restore + warm (`W`)**: fresh runner with identical toolchain and checkout path, exact-key `actions/cache/restore` (`fail-on-cache-miss: true`, no fallback keys), fresh Cargo target dir, requires `warm_local_hits > 0`.
- **Decision rule (`frost-kache-ci-observation/v1`)**:
  - Expected cached cost at assumed hit rate `h`: `E(h) = h * W + (1 - h) * M`.
  - Break-even hit rate: `h* = (M - P) / (M - W)` (null if `W >= P`).
  - Proposed CI rollout review gate: `h * W + (1 - h) * M < P` with median net
    savings `>= max(2.0 s, 5% of median P)` and positive paired lower bound
    across `>= 5` valid rounds.
  - Raw cache stores and environment dumps are never uploaded as public evidence.

## Separate macOS and Linux `samply` profiling receipts

[`scripts/bench-profile.sh`](../../scripts/bench-profile.sh) drives optional
release profiling with checksum-verified `samply` `0.13.1` (SHA-256 pins in
[`kache-experiment-policy.json`](kache-experiment-policy.json)):

- `--smoke`: runs a short `samply record --save-only` permission smoke (plus
  `perf stat -e task-clock` on Linux when installed) and writes a sanitized
  `frost-bench-profile-observation/v1` receipt (`kind: "permission_smoke"`).
- Default profile mode (`make bench-profile BENCH=ordered_sets FROST_KACHE=0`):
  builds with `CARGO_PROFILE_BENCH_DEBUG=line-tables-only`, selects the unique
  benchmark executable from Cargo JSON, unsets `FROST_BENCH_LIST`, records
  `profile.json.gz` and `bench.csv`, validates gzip integrity, parses profile
  JSON to confirm nonempty thread samples, validates nonempty benchmark CSV,
  and emits sanitized `observation.json` (`frost-bench-profile-observation/v1`).
- **Privacy boundary**: Raw `profile.json.gz`, Cargo JSON, logs, and symbols
  stay in private local scratch (`target/bench-profiles/`). The published
  observation omits usernames, hostnames, absolute checkout paths, and raw
  process command lines.
