## Purpose

Define the manual Linux `x86_64` `kache` CI transfer A/B experiment and platform-separated live `samply` profiling evidence contracts (`frost-q5l`) under [ADR-0018](../../../../../docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md).

## ADDED Requirements

### Requirement: Manual transfer-inclusive Linux `x86_64` `kache` A/B workflow before production CI changes
The repository SHALL provide a manual `workflow_dispatch`-only workflow (`.github/workflows/kache-experiment.yml`) and driver (`scripts/kache-ci-experiment.sh`) on `ubuntu-24.04` (`x86_64-unknown-linux-gnu`) with pinned Rust `1.99.1` and checksum-verified `kache 2.3.1` measuring Plain (`P`), Cold fill + cache upload (`M`), and cache restore + Warm build (`W`) across `>= 5` alternating blocks without modifying `.github/workflows/ci.yml`.

#### Scenario: Transfer-inclusive Linux A/B observation evaluates break-even cost and invalidates zero-hit warm arms
- GIVEN `.github/workflows/kache-experiment.yml`, `scripts/kache-ci-experiment.sh`, and fixture tests covering exact key restore, zero-hit warm arm rejection, and transfer failure detection
- WHEN the workflow runs on `ubuntu-24.04` or Bats tests validate the driver
- THEN `actionlint` passes, `.github/workflows/ci.yml` remains unchanged, zero-hit warm arms are rejected as invalid, and `frost-kache-ci-observation/v1` reports store/service bytes, break-even hit rate `h`, and whether `hW + (1 - h)M < P` clears `max(2 s, 5%)` without uploading raw cache stores or environment dumps

### Requirement: Platform-separated live `samply` profiling receipts with private raw profiles
`make bench-profile` SHALL record separate macOS `arm64` and Linux `x86_64` `samply 0.13.1` observations (`frost-bench-profile-observation/v1`) verifying gzip integrity, parseable JSON, nonempty thread samples, and valid benchmark CSV rows while keeping raw `profile.json.gz` files, symbols, hostnames, and absolute user paths out of public artifacts and honestly reporting any Linux `perf` permission block.

#### Scenario: Sanitized `samply` observation validates sample presence and excludes private host data
- GIVEN `make bench-profile BENCH=ordered_sets FROST_KACHE=0` on a supported host (or a Linux `perf` permission-denied fixture)
- WHEN `scripts/bench-profile.sh` validates and emits `frost-bench-profile-observation/v1`
- THEN passing captures confirm nonempty thread samples and CSV integrity with raw archives kept in private scratch, failing `perf` permissions record the exact failure reason honestly, and published receipts contain zero usernames, hostnames, or absolute paths
