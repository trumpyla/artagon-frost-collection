#!/usr/bin/env bats
# Target: Make recipes under Bash 3.2+, macOS/Linux with jq.
# Cargo is replaced by an inert fixture; these tests exercise gate decisions,
# not LLVM instrumentation or a real coverage run. Effects stay in Bats temp.

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_make=${FROST_TEST_MAKE:-make}
  frost_fixture="$BATS_TEST_TMPDIR/project with spaces"
  frost_cargo="$BATS_TEST_TMPDIR/cargo stub"
  export RUSTC="$BATS_TEST_TMPDIR/default rustc stub"
  frost_baseline="$frost_fixture/verification/crate-standards-validation/baseline-coverage.json"
  mkdir -p "${frost_baseline%/*}" "$frost_fixture/scripts" "$frost_fixture/verification/coverage"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$frost_fixture/Makefile"
  cp "$BATS_TEST_DIRNAME/../../scripts/coverage-observe.sh" "$frost_fixture/scripts/coverage-observe.sh"
  cp "$BATS_TEST_DIRNAME/../coverage/coverage-policy.json" "$frost_fixture/verification/coverage/coverage-policy.json"
  chmod +x "$frost_fixture/scripts/coverage-observe.sh"
  cp "$BATS_TEST_DIRNAME/../crate-standards-validation/baseline-coverage.json" "$frost_baseline"
  local archive_rel
  archive_rel=$(jq -r '.raw_summary_location' "$frost_baseline")
  mkdir -p "$frost_fixture/${archive_rel%/*}"
  cp "$BATS_TEST_DIRNAME/../../$archive_rel" "$frost_fixture/$archive_rel"
  export FROST_COVERAGE_HOST=aarch64-apple-darwin
  export FROST_COVERAGE_COMMIT=58cf8f9c35b355199727627d07ae34a4e2846d67
  export FROST_COVERAGE_TOOL_VERSION=0.9.3
  export FROST_LLVM_COV_VERSION='Homebrew LLVM version 23.1.7'
  export FROST_LLVM_PROFDATA_VERSION='Homebrew LLVM version 23.1.7'
  export FROST_COVERAGE_EXIT=0
  export FROST_COVERAGE_JSON_FILE="$BATS_TEST_TMPDIR/coverage-summary.json"
  jq -c '{data:[{totals:.totals, files:(.files | map({filename:.path, summary:.summary}))}]}' \
    "$frost_baseline" >"$FROST_COVERAGE_JSON_FILE"
  unset CARGO_BUILD_TARGET RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
  export LLVM_COV="$BATS_TEST_TMPDIR/llvm-cov stub"
  export LLVM_PROFDATA="$BATS_TEST_TMPDIR/llvm-profdata stub"
  cat >"$LLVM_COV" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$FROST_LLVM_COV_VERSION"
STUB
  cat >"$LLVM_PROFDATA" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$FROST_LLVM_PROFDATA_VERSION"
STUB
  chmod +x "$LLVM_COV" "$LLVM_PROFDATA"
  cat >"$frost_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ $1 == -vV ]]; then
  printf 'cargo 1.99.1\nrelease: 1.99.1\nhost: %s\n' "$FROST_COVERAGE_HOST"
  exit 0
fi
if [[ $1 == llvm-cov && ${2:-} == --version ]]; then
  printf 'cargo-llvm-cov %s\n' "$FROST_COVERAGE_TOOL_VERSION"
  exit 0
fi
if [[ $1 != llvm-cov ]]; then
  printf 'unexpected fixture invocation\n' >&2
  exit 64
fi
while [[ $# -gt 0 ]]; do
  if [[ $1 == --output-path && $# -ge 2 ]]; then
    cp "$FROST_COVERAGE_JSON_FILE" "$2"
    exit "$FROST_COVERAGE_EXIT"
  fi
  shift
done
printf 'coverage output path missing\n' >&2
exit 64
STUB
  chmod +x "$frost_cargo"
  cat >"$RUSTC" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\ncommit-hash: %s\nhost: %s\n' "$FROST_COVERAGE_COMMIT" "$FROST_COVERAGE_HOST"
STUB
  chmod +x "$RUSTC"
}

run_coverage_gate() {
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" coverage-gate "$@"
}

@test "coverage ratchet accepts its exact baseline with an unquoted scope" {
  run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.host_target == "aarch64-apple-darwin" and
    .rustc_commit == "58cf8f9c35b355199727627d07ae34a4e2846d67" and
    .llvm_pair_scope == "external_llvm_pair" and
    .llvm_cov_version == "Homebrew LLVM version 23.1.7" and
    .llvm_profdata_version == "Homebrew LLVM version 23.1.7" and
    .ratchet_mode == "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"
}

@test "W1-M21: mismatched rustc commit or LLVM tool versions cannot claim exact Apple ratchet scope" {
  FROST_COVERAGE_COMMIT=0000000000000000000000000000000000000000 run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"

  FROST_LLVM_COV_VERSION='Homebrew LLVM version 22.1.0' run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"

  FROST_LLVM_PROFDATA_VERSION='Homebrew LLVM version 22.1.0' run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"

  LLVM_COV="" LLVM_PROFDATA="" run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.llvm_pair_scope == "bundled_llvm_tools" and
    .llvm_cov_version == "unknown" and
    .llvm_profdata_version == "unknown" and
    .ratchet_mode != "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"

  LLVM_PROFDATA="" run_coverage_gate
  [ "$status" -eq 2 ]
}

@test "W1-H11: coverage ratchet rejects offsetting 0/1 new file, zero-denominator new file, stale totals, and missing eligible source file" {
  local base_json_file="$FROST_COVERAGE_JSON_FILE"

  # Add a 0/1 uncovered new library file while bumping an existing file by +100/+100
  # so per-file sums reconcile exactly with totals AND aggregate ratios strictly increase.
  local offsetting_json_file="$BATS_TEST_TMPDIR/offsetting.json"
  jq -c '
    .data[0].files[0].summary.lines.covered += 100 |
    .data[0].files[0].summary.lines.count += 100 |
    .data[0].files[0].summary.regions.covered += 100 |
    .data[0].files[0].summary.regions.count += 100 |
    .data[0].files[0].summary.functions.covered += 100 |
    .data[0].files[0].summary.functions.count += 100 |
    .data[0].totals.lines.covered += 100 |
    .data[0].totals.lines.count += 101 |
    .data[0].totals.regions.covered += 100 |
    .data[0].totals.regions.count += 101 |
    .data[0].totals.functions.covered += 100 |
    .data[0].totals.functions.count += 101 |
    .data[0].files += [{
      filename: "crates/frost-core/src/new_uncovered.rs",
      summary: {
        lines: {count: 1, covered: 0},
        regions: {count: 1, covered: 0},
        functions: {count: 1, covered: 0}
      }
    }]
  ' "$base_json_file" >"$offsetting_json_file"
  FROST_COVERAGE_JSON_FILE="$offsetting_json_file" run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'new_uncovered.rs below lines threshold'* ]]

  # Borderline new file at 904/1000 lines fails exact 1000*c >= 905*n check; 905/905/855 passes
  # with internally reconciled per-file sums and totals.
  local borderline_fail_file="$BATS_TEST_TMPDIR/borderline-fail.json"
  local borderline_pass_file="$BATS_TEST_TMPDIR/borderline-pass.json"
  jq -c '
    .data[0].files[0].summary.lines.covered += 40000 |
    .data[0].files[0].summary.lines.count += 40000 |
    .data[0].files[0].summary.regions.covered += 40000 |
    .data[0].files[0].summary.regions.count += 40000 |
    .data[0].files[0].summary.functions.covered += 40000 |
    .data[0].files[0].summary.functions.count += 40000 |
    .data[0].files += [{
      filename: "crates/frost-core/src/new_borderline.rs",
      summary: {
        lines: {count: 1000, covered: 904},
        regions: {count: 1000, covered: 905},
        functions: {count: 1000, covered: 855}
      }
    }] |
    .data[0].totals.lines.covered += 40904 |
    .data[0].totals.lines.count += 41000 |
    .data[0].totals.regions.covered += 40905 |
    .data[0].totals.regions.count += 41000 |
    .data[0].totals.functions.covered += 40855 |
    .data[0].totals.functions.count += 41000
  ' "$base_json_file" >"$borderline_fail_file"
  FROST_COVERAGE_JSON_FILE="$borderline_fail_file" run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'new_borderline.rs below lines threshold'* ]]

  jq -c '
    .data[0].files[-1].summary.lines.covered = 905 |
    .data[0].totals.lines.covered += 1
  ' "$borderline_fail_file" >"$borderline_pass_file"
  FROST_COVERAGE_JSON_FILE="$borderline_pass_file" run_coverage_gate
  [ "$status" -eq 0 ]

  # Stale aggregate totals that disagree with zeroed per-file rows fail closed.
  local stale_totals_json_file="$BATS_TEST_TMPDIR/stale-totals.json"
  jq -c '
    .data[0].files |= map(
      .summary.lines.covered = 0 |
      .summary.regions.covered = 0 |
      .summary.functions.covered = 0
    )
  ' "$base_json_file" >"$stale_totals_json_file"
  FROST_COVERAGE_JSON_FILE="$stale_totals_json_file" run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'disagree with sum of file rows'* ]]

  # Zero-denominator new file without explicit disposition fails closed.
  local zero_denom_json_file="$BATS_TEST_TMPDIR/zero-denom.json"
  jq -c '
    .data[0].files += [{
      filename: "crates/frost-core/src/new_zero_denom.rs",
      summary: {
        lines: {count: 0, covered: 0},
        regions: {count: 0, covered: 0},
        functions: {count: 0, covered: 0}
      }
    }]
  ' "$base_json_file" >"$zero_denom_json_file"
  FROST_COVERAGE_JSON_FILE="$zero_denom_json_file" run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'zero lines denominator without explicit disposition'* ]]

  # Eligible newly added library source file present on disk but absent from source-summary.json fails closed.
  mkdir -p "$frost_fixture/crates/frost-core/src"
  printf 'pub fn unmeasured() -> u32 { 1 }\n' >"$frost_fixture/crates/frost-core/src/unmapped_new.rs"
  FROST_COVERAGE_JSON_FILE="$base_json_file" run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing mapped coverage for eligible library source file: crates/frost-core/src/unmapped_new.rs'* ]]
}

@test "coverage ratchet rejects a decrease still above the portable floor" {
  jq -c '
    .data[0].files[0].summary.lines.covered -= 1 |
    .data[0].totals.lines.covered -= 1 |
    .data[0].totals.lines.percent =
      (.data[0].totals.lines.covered * 100 / .data[0].totals.lines.count)' \
    "$FROST_COVERAGE_JSON_FILE" >"$FROST_COVERAGE_JSON_FILE.tmp"
  mv "$FROST_COVERAGE_JSON_FILE.tmp" "$FROST_COVERAGE_JSON_FILE"
  run_coverage_gate
  [ "$status" -ne 0 ]
  [ -s "$frost_fixture/target/coverage/source-summary.json" ]
  [ -s "$frost_fixture/target/coverage/scope-metadata.json" ]
}

@test "coverage ratchet rejects malformed baseline metric types" {
  jq '.totals.lines.percent = "unknown"' "$frost_baseline" >"$frost_baseline.tmp"
  mv "$frost_baseline.tmp" "$frost_baseline"
  run_coverage_gate
  [ "$status" -ne 0 ]
}

@test "a coverage command failure preserves the emitted summary and scope" {
  FROST_COVERAGE_EXIT=1 run_coverage_gate
  [ "$status" -ne 0 ]
  [ -s "$frost_fixture/target/coverage/source-summary.json" ]
  [ -s "$frost_fixture/target/coverage/scope-metadata.json" ]
}

@test "coverage ratchet rejects a missing baseline metric" {
  jq 'del(.totals.lines)' "$frost_baseline" >"$frost_baseline.tmp"
  mv "$frost_baseline.tmp" "$frost_baseline"
  run_coverage_gate
  [ "$status" -ne 0 ]
}

@test "cross-target coverage identifies adoption-floor-only scope" {
  FROST_COVERAGE_HOST=x86_64-unknown-linux-gnu run_coverage_gate
  [ "$status" -eq 0 ]
  jq -e '.host_target == "x86_64-unknown-linux-gnu" and
    .ratchet_mode == "portable_adoption_floor_only_cross_target"' \
    "$frost_fixture/target/coverage/scope-metadata.json"
}

@test "a different coverage tool cannot claim an exact baseline scope" {
  FROST_COVERAGE_TOOL_VERSION=0.9.2 run_coverage_gate
  if [[ $status -eq 0 ]]; then
    jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
      "$frost_fixture/target/coverage/scope-metadata.json"
  fi
}

@test "a different exclusion cannot claim an exact baseline scope" {
  run_coverage_gate 'COVERAGE_IGNORE_REGEX=(^|/)(tests|examples)/'
  if [[ $status -eq 0 ]]; then
    jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
      "$frost_fixture/target/coverage/scope-metadata.json"
  fi
}

@test "an explicit different build target cannot claim the host baseline" {
  CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu run_coverage_gate
  if [[ $status -eq 0 ]]; then
    jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
      "$frost_fixture/target/coverage/scope-metadata.json"
  fi
}

@test "an overridden compiler cannot claim the Cargo executable version as its scope" {
  frost_rustc="$BATS_TEST_TMPDIR/rustc stub"
  cat >"$frost_rustc" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.2\nrelease: 1.99.2\nhost: aarch64-apple-darwin\n'
STUB
  chmod +x "$frost_rustc"
  RUSTC="$frost_rustc" run_coverage_gate
  if [[ $status -eq 0 ]]; then
    jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
      "$frost_fixture/target/coverage/scope-metadata.json"
  fi
}

@test "the default compiler identity is measured independently of Cargo" {
  frost_compiler_bin="$BATS_TEST_TMPDIR/compiler bin"
  mkdir -p "$frost_compiler_bin"
  cat >"$frost_compiler_bin/rustc" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.2\nrelease: 1.99.2\nhost: aarch64-apple-darwin\n'
STUB
  chmod +x "$frost_compiler_bin/rustc"
  unset RUSTC
  PATH="$frost_compiler_bin:$PATH" run_coverage_gate
  if [[ $status -eq 0 ]]; then
    jq -e '.ratchet_mode != "scoped_exact_ratchet_enforced"' \
      "$frost_fixture/target/coverage/scope-metadata.json"
  fi
}

make_observe_fixture() {
  observe_root="$BATS_TEST_TMPDIR/observe with spaces"
  observe_bin="$BATS_TEST_TMPDIR/bin with spaces"
  mkdir -p "$observe_root/scripts" "$observe_root/verification/coverage" "$observe_bin"
  cp "$BATS_TEST_DIRNAME/../../scripts/coverage-observe.sh" "$observe_root/scripts/coverage-observe.sh"
  cp "$BATS_TEST_DIRNAME/../coverage/coverage-policy.json" "$observe_root/verification/coverage/coverage-policy.json"
  chmod +x "$observe_root/scripts/coverage-observe.sh"
}

@test "coverage-observe list-profiles enumerates all 10 isolated profiles including succinct and lpm" {
  make_observe_fixture
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" list-profiles
  [ "$status" -eq 0 ]
  local expected
  expected=$(printf '%s\n' core-only alloc int-set succinct interval lpm prefix mphf filter concurrent)
  [ "$output" = "$expected" ]
}

@test "W1-H4: coverage-observe profiles fails closed on missing, /dev/null, malformed, empty, truncated, or duplicate policy" {
  make_observe_fixture
  local out_dir="$observe_root/prof-bad-out"

  # /dev/null policy (non-regular file) must exit 2 and emit zero artifacts on both Bash 3.2 and 5.x.
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY=/dev/null CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]

  # Missing policy file.
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY="$observe_root/missing.json" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]

  # Malformed JSON policy.
  printf '{not json\n' >"$observe_root/malformed.json"
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY="$observe_root/malformed.json" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]

  # Empty profiles array.
  jq '.isolated_profiles.profiles = []' "$observe_root/verification/coverage/coverage-policy.json" >"$observe_root/empty.json"
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY="$observe_root/empty.json" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]

  # Truncated subset (2 profiles).
  jq '.isolated_profiles.profiles = .isolated_profiles.profiles[0:2]' \
    "$observe_root/verification/coverage/coverage-policy.json" >"$observe_root/truncated.json"
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY="$observe_root/truncated.json" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]

  # Duplicate profile entry.
  jq '.isolated_profiles.profiles[9].name = .isolated_profiles.profiles[0].name' \
    "$observe_root/verification/coverage/coverage-policy.json" >"$observe_root/dup.json"
  FROST_REPO_ROOT="$observe_root" FROST_COVERAGE_POLICY="$observe_root/dup.json" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" profiles --output-dir "$out_dir"
  [ "$status" -eq 2 ]
  [ ! -e "$out_dir" ]
}

@test "coverage-observe branch accepts positive branch denominator and writes v2 observation" {
  make_observe_fixture
  local raw="$observe_root/branch-summary.json"
  local obs="$observe_root/branch-observation.json"
  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 100, "covered": 92},
        "functions": {"count": 20, "covered": 18},
        "regions": {"count": 150, "covered": 140},
        "branches": {"count": 40, "covered": 30}
      },
      "files": [
        {
          "filename": "crates/frost-core/src/plan.rs",
          "summary": {
            "lines": {"count": 100, "covered": 92},
            "functions": {"count": 20, "covered": 18},
            "regions": {"count": 150, "covered": 140},
            "branches": {"count": 40, "covered": 30}
          }
        }
      ]
    }
  ]
}
JSON
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-branch --raw "$raw" --output "$obs"
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-coverage-observation/v2" and
    .kind == "branch" and
    .status == "measured" and
    .reason == null and
    .totals.branches.count == 40 and
    .totals.branches.covered == 30 and
    .totals.branches.percent == 75 and
    .totals.branches.status == "measured" and
    (.raw_artifact.sha256 | length == 64)
  ' "$obs"
}

@test "coverage-observe branch marks zero branch denominator unmeasured with null percent and exits 3" {
  make_observe_fixture
  local raw="$observe_root/zero-branch.json"
  local obs="$observe_root/zero-branch-obs.json"
  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 100, "covered": 90},
        "functions": {"count": 20, "covered": 17},
        "regions": {"count": 150, "covered": 135},
        "branches": {"count": 0, "covered": 0, "percent": 0.0}
      },
      "files": []
    }
  ]
}
JSON
  local raw_before
  raw_before=$(cat "$raw")
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-branch --raw "$raw" --output "$obs"
  [ "$status" -eq 3 ]
  [ "$(cat "$raw")" = "$raw_before" ]
  jq -e '
    .status == "unmeasured" and
    .reason == "zero_branch_denominator" and
    .totals.branches.count == 0 and
    .totals.branches.percent == null and
    .totals.branches.status == "unmeasured"
  ' "$obs"
}

@test "coverage-observe branch rejects missing or malformed branch totals" {
  make_observe_fixture
  local raw="$observe_root/bad-branch.json"
  local obs="$observe_root/bad-branch-obs.json"
  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 10, "covered": 10},
        "functions": {"count": 2, "covered": 2},
        "regions": {"count": 10, "covered": 10}
      },
      "files": []
    }
  ]
}
JSON
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-branch --raw "$raw" --output "$obs"
  [ "$status" -eq 2 ]

  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 10, "covered": 10},
        "functions": {"count": 2, "covered": 2},
        "regions": {"count": 10, "covered": 10},
        "branches": {"count": 5, "covered": 6}
      },
      "files": []
    }
  ]
}
JSON
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-branch --raw "$raw" --output "$obs"
  [ "$status" -eq 2 ]
}

@test "coverage-observe branch preserves raw summary and records tool_exit_code on command failure" {
  make_observe_fixture
  local cargo_fail="$observe_bin/cargo-fail"
  cat >"$cargo_fail" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == --version ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == llvm-cov && ${2:-} == --version ]]; then
  printf 'cargo-llvm-cov 0.9.3\n'
  exit 0
fi
while [[ $# -gt 0 ]]; do
  if [[ $1 == --output-path && $# -ge 2 ]]; then
    printf '{"partial":true}\n' >"$2"
    exit 17
  fi
  shift
done
exit 17
STUB
  chmod +x "$cargo_fail"

  local out_dir="$observe_root/branch-out"
  FROST_REPO_ROOT="$observe_root" CARGO="$cargo_fail" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    branch --output-dir "$out_dir" --target-dir "$observe_root/branch-target"
  [ "$status" -eq 17 ]
  [ -s "$out_dir/branch-summary.json" ]
  jq -e '.status == "tool_failed" and .tool_exit_code == 17 and (.raw_artifact.sha256 | length == 64)' \
    "$out_dir/branch-observation.json"
}

@test "coverage-observe rejects partial LLVM_COV override without LLVM_PROFDATA" {
  make_observe_fixture
  LLVM_COV=/usr/bin/true LLVM_PROFDATA="" FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile core-only --output-dir "$observe_root/out" --target-dir "$observe_root/tgt"
  [ "$status" -eq 2 ]
  [[ "$output" == *'LLVM_COV and LLVM_PROFDATA must both be set'* ]]
}

@test "coverage-observe profile rejects unknown profile name" {
  make_observe_fixture
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile nonexistent-row --output-dir "$observe_root/out" --target-dir "$observe_root/tgt"
  [ "$status" -eq 2 ]
  [[ "$output" == *'unknown coverage profile'* ]]
}

@test "coverage-observe profile validates isolated graph, probe execution, and mapped engines" {
  make_observe_fixture
  local cargo_prof="$observe_bin/cargo-profile"
  cat >"$cargo_prof" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case ${1:-} in
  --version)
    printf 'cargo 1.99.1\n'
    exit 0
    ;;
  tree)
    printf '%s\n' "${STUB_TREE_OUTPUT:?}"
    exit 0
    ;;
  llvm-cov)
    if [[ ${2:-} == --version ]]; then
      printf 'cargo-llvm-cov 0.9.3\n'
      exit 0
    fi
    out_path=""
    while [[ $# -gt 0 ]]; do
      if [[ $1 == --output-path && $# -ge 2 ]]; then
        out_path=$2
        shift 2
        continue
      fi
      shift
    done
    printf '%s\n' "${STUB_COV_JSON:?}" >"$out_path"
    printf '%s\n' "${STUB_TEST_LOG:-test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out}"
    exit 0
    ;;
  *)
    exit 64
    ;;
esac
STUB
  chmod +x "$cargo_prof"

  local ok_tree ok_json ok_json_file="$BATS_TEST_TMPDIR/ok_cov.json"
  ok_tree=$(printf '%s\n' \
    '0frost-collections v0.4.0 [succinct]' \
    '1frost-core v0.4.0 [alloc,domain]' \
    '2frost-domain v0.4.0 [alloc]' \
    '1frost-integer v0.4.0 [alloc,succinct]' \
    '1frost-test-support v0.4.0 []')
  cat >"$ok_json_file" <<JSON
{
  "data": [
    {
      "totals": {
        "lines": {"count": 50, "covered": 45},
        "functions": {"count": 10, "covered": 9},
        "regions": {"count": 80, "covered": 72},
        "branches": {"count": 0, "covered": 0}
      },
      "files": [
        {
          "filename": "$observe_root/crates/frost-core/src/read.rs",
          "summary": {
            "lines": {"count": 20, "covered": 18},
            "functions": {"count": 4, "covered": 4},
            "regions": {"count": 30, "covered": 27}
          }
        },
        {
          "filename": "$observe_root/crates/frost-integer/src/succinct/elias_fano.rs",
          "summary": {
            "lines": {"count": 30, "covered": 27},
            "functions": {"count": 6, "covered": 5},
            "regions": {"count": 50, "covered": 45}
          }
        }
      ]
    }
  ]
}
JSON
  ok_json=$(<"$ok_json_file")

  STUB_TREE_OUTPUT="$ok_tree" STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-out" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-coverage-observation/v2" and
    .kind == "profile" and
    .profile == "succinct" and
    .status == "measured" and
    .executed_test_count == 1 and
    .executed_test_selector == "profile_succinct_probe" and
    (.argv | index("--features") != null) and
    (.argv | index("frost-collections/succinct") != null) and
    (.argv | index("--exclude-from-test") != null) and
    (.argv | index("--exclude-from-report") != null) and
    ([.files[].path] == ["crates/frost-core/src/read.rs", "crates/frost-integer/src/succinct/elias_fano.rs"])
  ' "$observe_root/p-out/succinct/observation.json"

  # Wrong profile feature graph (int-set leaked into succinct or std leaked into core-only) fails with exit 4.
  local bad_tree
  bad_tree=$(printf '%s\n' \
    '0frost-collections v0.4.0 [succinct]' \
    '1frost-core v0.4.0 [alloc,std]' \
    '1frost-integer v0.4.0 [alloc,int-set,succinct]')
  STUB_TREE_OUTPUT="$bad_tree" STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-bad-tree" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 4 ]

  # Flat cargo tree output without numeric --prefix depth fails closed with exit 4.
  local flat_tree
  flat_tree=$(printf '%s\n' \
    'frost-collections v0.4.0 [succinct]' \
    'frost-core v0.4.0 [alloc,domain]' \
    'frost-domain v0.4.0 [alloc]' \
    'frost-integer v0.4.0 [alloc,succinct]' \
    'frost-test-support v0.4.0 []')
  STUB_TREE_OUTPUT="$flat_tree" STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-flat-tree" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 4 ]

  # Zero executed tests fails closed with exit 5.
  STUB_TREE_OUTPUT="$ok_tree" STUB_COV_JSON="$ok_json" \
    STUB_TEST_LOG='test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out' \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-zero" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 5 ]

  # Unexpected mapped package outside report_packages fails with exit 6.
  local leaked_file_json
  leaked_file_json=$(printf '%s\n' "$ok_json" | jq '
    .data[0].files += [{
      filename: "crates/frost-stored/src/lib.rs",
      summary: {
        lines: {count: 10, covered: 10},
        functions: {count: 1, covered: 1},
        regions: {count: 10, covered: 10}
      }
    }]
  ')
  STUB_TREE_OUTPUT="$ok_tree" STUB_COV_JSON="$leaked_file_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-leak" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 6 ]

  # W1-M19: Pure malformed cargo tree output fails closed with exit 4 (never [] -> exit 0).
  STUB_TREE_OUTPUT='not a valid tree line' STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-malformed-pure" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 4 ]

  # W1-M19: Mixed valid + suffixed/malformed cargo tree line fails closed with exit 4.
  local mixed_bad_tree
  mixed_bad_tree=$(printf '%s\n%s\n' "$ok_tree" 'frost-stored v0.4.0 [std] unexpected-suffix')
  STUB_TREE_OUTPUT="$mixed_bad_tree" STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-malformed-mixed" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 4 ]

  # W1-M19: Exercised engine mapped with count > 0 but 0 covered lines fails closed with exit 6.
  local zero_cov_engine_json
  zero_cov_engine_json=$(printf '%s\n' "$ok_json" | jq '
    .data[0].files[1].summary.lines.covered = 0
  ')
  STUB_TREE_OUTPUT="$ok_tree" STUB_COV_JSON="$zero_cov_engine_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-zero-cov" --target-dir "$observe_root/p-tgt"
  [ "$status" -eq 6 ]
}

@test "W1-M18: validate-workspace binds producer provenance receipt, rejects relabeling and failed producers, and enforces workspace compare rules" {
  make_observe_fixture
  local raw="$observe_root/linux-summary.json"
  local apple_raw="$observe_root/apple-summary.json"
  local linux_receipt="$observe_root/linux-scope-metadata.json"
  local apple_receipt="$observe_root/apple-scope-metadata.json"
  local failed_receipt="$observe_root/failed-scope-metadata.json"
  local tree="$observe_root/linux-tree.txt"
  local linux_ws="$observe_root/linux-ws.json"
  local apple_ws="$observe_root/apple-ws.json"
  local linux_prof="$observe_root/linux-prof.json"
  local failed_ws="$observe_root/failed-ws.json"
  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 1000, "covered": 960},
        "functions": {"count": 200, "covered": 190},
        "regions": {"count": 1500, "covered": 1440},
        "branches": {"count": 0, "covered": 0}
      },
      "files": [
        {
          "filename": "crates/frost-core/src/read.rs",
          "summary": {
            "lines": {"count": 1000, "covered": 960},
            "functions": {"count": 200, "covered": 190},
            "regions": {"count": 1500, "covered": 1440}
          }
        }
      ]
    }
  ]
}
JSON
  jq '.data[0].totals.lines.covered = 955 | .data[0].files[0].summary.lines.covered = 955' "$raw" >"$apple_raw"

  local raw_sha="" apple_sha=""
  if command -v sha256sum >/dev/null 2>&1; then
    raw_sha=$(sha256sum "$raw")
    apple_sha=$(sha256sum "$apple_raw")
  else
    raw_sha=$(shasum -a 256 "$raw")
    apple_sha=$(shasum -a 256 "$apple_raw")
  fi
  raw_sha=${raw_sha%% *}
  apple_sha=${apple_sha%% *}

  printf '%s\n' \
    '0frost-collections v0.4.0 [default,std]' \
    '1frost-core v0.4.0 [alloc,domain,std]' >"$tree"

  local tree_canonical_graph tree_graph_sha=""
  tree_canonical_graph=$(jq -Sc -n '[
    {"pkg":"frost-collections","version":"v0.4.0","source":"registry","features":["default","std"],"deps":["frost-core@v0.4.0(registry)[alloc,domain,std]"],"topology_verified":true},
    {"pkg":"frost-core","version":"v0.4.0","source":"registry","features":["alloc","domain","std"],"deps":[],"topology_verified":true}
  ] | sort_by(.pkg, .version, .source, (.features | join(",")), (.deps | join(",")))')
  if command -v sha256sum >/dev/null 2>&1; then
    tree_graph_sha=$(printf '%s' "$tree_canonical_graph" | sha256sum)
  else
    tree_graph_sha=$(printf '%s' "$tree_canonical_graph" | shasum -a 256)
  fi
  tree_graph_sha=${tree_graph_sha%% *}

  jq -n --arg sha "$raw_sha" --arg graph_sha "$tree_graph_sha" '{
    schema: "frost-coverage-scope/v1",
    host_target: "x86_64-unknown-linux-gnu",
    host_triple: "x86_64-unknown-linux-gnu",
    toolchain_version: "1.99.1",
    rustc_commit: "58cf8f9c35b355199727627d07ae34a4e2846d67",
    tool_version: "cargo-llvm-cov 0.9.3",
    llvm_pair_scope: "bundled_llvm_tools",
    llvm_cov_version: "LLVM version 23.1.1",
    llvm_profdata_version: "LLVM version 23.1.1",
    source_revision: "1ab66156d7f5298ddf8b853662ca2c51c6fb5d39",
    source_dirty: false,
    features: "all-features",
    ignore_filename_regex: "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/",
    command_argv: ["cargo", "llvm-cov", "--workspace", "--all-features", "--locked"],
    raw_summary_sha256: $sha,
    resolved_graph_sha256: $graph_sha,
    tool_exit_code: 0
  }' >"$linux_receipt"

  jq --arg sha "$apple_sha" '
    .host_target = "aarch64-apple-darwin" |
    .host_triple = "aarch64-apple-darwin" |
    .raw_summary_sha256 = $sha
  ' "$linux_receipt" >"$apple_receipt"

  # Omitting --producer-receipt fails closed with exit 2.
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --output "$linux_ws" \
    --target x86_64-unknown-linux-gnu --tree-file "$tree"
  [ "$status" -eq 2 ]

  # Reusing an Apple raw export with a Linux producer receipt fails closed (digest mismatch -> exit 4).
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$apple_raw" --producer-receipt "$linux_receipt" \
    --output "$linux_ws" --target x86_64-unknown-linux-gnu --tree-file "$tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'disagrees with producer receipt'* ]]

  # Relabeling an Apple receipt with --target x86_64-unknown-linux-gnu fails closed (exit 4).
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$apple_raw" --producer-receipt "$apple_receipt" \
    --output "$linux_ws" --target x86_64-unknown-linux-gnu --tree-file "$tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'disagrees with producer receipt host_target'* ]]

  # Non-zero producer exit emits tool_failed and exits non-zero (never status == measured).
  jq '.tool_exit_code = 42' "$linux_receipt" >"$failed_receipt"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$failed_receipt" \
    --output "$failed_ws" --target x86_64-unknown-linux-gnu --tree-file "$tree"
  [ "$status" -eq 42 ]
  jq -e '.status == "tool_failed" and .tool_exit_code == 42 and .totals == null' "$failed_ws"

  # Genuine Linux receipt with matching resolved_graph_sha256 produces a verified offline v2 observation.
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$linux_ws" --target x86_64-unknown-linux-gnu --tree-file "$tree" --require-clean
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-coverage-observation/v2" and
    .kind == "workspace" and
    .profile == "workspace-all-features" and
    .status == "measured" and
    .target == "x86_64-unknown-linux-gnu" and
    .source_revision == "1ab66156d7f5298ddf8b853662ca2c51c6fb5d39" and
    .source_dirty == false and
    (.argv | length == 5) and
    (.resolved_feature_graph | length == 2) and
    .resolved_graph_provenance == "receipt_digest_verified" and
    .resolved_graph_provenance_verified == true and
    (.resolved_graph_sha256 | length == 64) and
    (.raw_artifact.sha256 | length == 64) and
    (.raw_artifact.immutable_archive_name == ("source-summary-" + .raw_artifact.sha256 + ".json"))
  ' "$linux_ws"

  # Verified offline positive control with valid unmeasured 0/0 branches passes self-comparison.
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$linux_ws"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"status": "passed"'* ]]

  # Changing one dependency edge while holding raw export and producer receipt fixed fails closed (exit 4).
  local mutated_tree="$observe_root/mutated-tree.txt"
  printf '%s\n' \
    '0frost-collections v0.4.0 [default,std]' \
    '0frost-core v0.4.0 [alloc,domain,std]' >"$mutated_tree"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$observe_root/mutated-tree-ws.json" --tree-file "$mutated_tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'disagrees with producer receipt resolved_graph_sha256'* ]]

  local mutated_graph_json
  mutated_graph_json=$(jq -c '.[0].deps = []' <<<"$tree_canonical_graph")
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$observe_root/mutated-json-ws.json" --resolved-graph-json "$mutated_graph_json"
  [ "$status" -eq 4 ]
  [[ "$output" == *'disagrees with producer receipt resolved_graph_sha256'* ]]

  # Unbound offline import without resolved_graph_sha256 is refused by --require-clean and rejected by compare.
  local unbound_receipt="$observe_root/unbound-receipt.json"
  local unbound_ws="$observe_root/unbound-ws.json"
  jq 'del(.resolved_graph_sha256)' "$linux_receipt" >"$unbound_receipt"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$unbound_receipt" \
    --output "$unbound_ws" --tree-file "$mutated_tree" --require-clean
  [ "$status" -eq 4 ]
  [[ "$output" == *'refuses unbound offline graph import'* ]]

  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$unbound_receipt" \
    --output "$unbound_ws" --tree-file "$mutated_tree"
  [ "$status" -eq 0 ]
  jq -e '
    .resolved_graph_provenance == "unbound_offline_import" and
    .resolved_graph_provenance_verified == false
  ' "$unbound_ws"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unbound_ws" "$unbound_ws"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Forged measured record carrying non-zero, missing, null, or non-numeric tool_exit_code is rejected by compare (exit 3).
  local forged_exit="$observe_root/forged-exit.json"
  jq '.tool_exit_code = 42' "$linux_ws" >"$forged_exit"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$forged_exit"
  [ "$status" -eq 3 ]
  [[ "$output" == *'"status": "tool_failed_input"'* ]]

  jq 'del(.tool_exit_code)' "$linux_ws" >"$forged_exit"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$forged_exit"
  [ "$status" -eq 3 ]
  [[ "$output" == *'"status": "tool_failed_input"'* ]]

  jq '.tool_exit_code = null' "$linux_ws" >"$forged_exit"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$forged_exit"
  [ "$status" -eq 3 ]
  [[ "$output" == *'"status": "tool_failed_input"'* ]]

  jq '.tool_exit_code = false' "$linux_ws" >"$forged_exit"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$forged_exit"
  [ "$status" -eq 3 ]
  [[ "$output" == *'"status": "tool_failed_input"'* ]]

  # Explicit empty --argv-json [] fails closed against non-empty receipt command_argv (exit 4).
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$observe_root/empty-argv.json" --argv-json '[]' --tree-file "$tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'--argv-json disagrees with producer receipt command_argv'* ]]

  # Synthetic bundled:LLVM placeholder in producer receipt is rejected (exit 4).
  local synth_receipt="$observe_root/synth-receipt.json"
  jq '.llvm_cov_version = "bundled:LLVM 23.1.1" | .llvm_profdata_version = "bundled:LLVM 23.1.1"' \
    "$linux_receipt" >"$synth_receipt"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$synth_receipt" \
    --output "$observe_root/synth-ws.json" --tree-file "$tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'missing known compiler or LLVM tool identities'* ]]

  # Non-SHA source_revision ("bogus") in producer receipt fails closed (exit 4).
  local bogus_receipt="$observe_root/bogus-receipt.json"
  jq '.source_revision = "bogus"' "$linux_receipt" >"$bogus_receipt"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$bogus_receipt" \
    --output "$observe_root/bogus-ws.json" --tree-file "$tree"
  [ "$status" -eq 4 ]
  [[ "$output" == *'40-hex commit SHA'* ]]

  # Live cargo tree resolution verifies checkout HEAD matches receipt source_revision and is clean.
  local live_cargo="$observe_bin/cargo-live-tree"
  cat >"$live_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == tree ]]; then
  printf '0frost-collections v0.4.0 [default,std]\n1frost-core v0.4.0 [alloc,domain,std]\n'
  exit 0
fi
exit 64
STUB
  local live_git="$observe_bin/git-live-tree"
  cat >"$live_git" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
while [[ ${1:-} == -C ]]; do
  shift 2
done
case ${1:-} in
  rev-parse)
    printf '%s\n' "${STUB_GIT_HEAD:?}"
    exit 0
    ;;
  status)
    if [[ ${STUB_GIT_STATUS_EXIT:-0} -ne 0 ]]; then
      exit "${STUB_GIT_STATUS_EXIT}"
    fi
    printf '%s' "${STUB_GIT_STATUS_OUT:-}"
    exit 0
    ;;
  *)
    exit 1
    ;;
esac
STUB
  chmod +x "$live_cargo" "$live_git"

  STUB_GIT_HEAD="0000000000000000000000000000000000000000" \
    FROST_REPO_ROOT="$observe_root" CARGO="$live_cargo" GIT="$live_git" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$observe_root/live-mismatch.json"
  [ "$status" -eq 4 ]
  [[ "$output" == *'disagrees with producer receipt source_revision'* ]]

  STUB_GIT_HEAD="1ab66156d7f5298ddf8b853662ca2c51c6fb5d39" STUB_GIT_STATUS_OUT=" M Cargo.toml" \
    FROST_REPO_ROOT="$observe_root" CARGO="$live_cargo" GIT="$live_git" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$linux_receipt" \
    --output "$observe_root/live-dirty.json"
  [ "$status" -eq 4 ]
  [[ "$output" == *'dirty checkout'* ]]

  STUB_GIT_HEAD="1ab66156d7f5298ddf8b853662ca2c51c6fb5d39" STUB_GIT_STATUS_OUT="" \
    FROST_REPO_ROOT="$observe_root" CARGO="$live_cargo" GIT="$live_git" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw" --producer-receipt "$unbound_receipt" \
    --output "$observe_root/live-ok.json"
  [ "$status" -eq 0 ]
  jq -e '
    .resolved_feature_graph | length == 2 and all(.[]; .topology_verified == true)
  ' "$observe_root/live-ok.json"
  jq -e '
    .resolved_graph_provenance == "live_checkout_verified" and
    .resolved_graph_provenance_verified == true
  ' "$observe_root/live-ok.json"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$observe_root/live-ok.json" "$observe_root/live-ok.json"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"status": "passed"'* ]]

  # Impossible per-file branch counter (-1/0) fails workspace compare (exit 2).
  local bad_branch_ws="$observe_root/linux-ws-bad-branch.json"
  jq '.files[0].summary.branches = {count: 0, covered: -1, percent: null, status: "unmeasured"}' \
    "$linux_ws" >"$bad_branch_ws"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$bad_branch_ws"
  [ "$status" -eq 2 ]
  [[ "$output" == *'"status": "inconsistent_totals"'* ]]

  # Compensating negative and overflow per-file counters with unchanged sum fail compare (exit 2).
  local comp_ws="$observe_root/linux-ws-compensating.json"
  jq '
    .files = [
      {
        path: "crates/frost-core/src/read.rs",
        summary: {
          lines: {count: 950, covered: 961, percent: 101.1, status: "measured"},
          regions: {count: 1450, covered: 1440, percent: 99.3, status: "measured"},
          functions: {count: 190, covered: 190, percent: 100, status: "measured"},
          branches: {count: 0, covered: 0, percent: null, status: "unmeasured"}
        }
      },
      {
        path: "crates/frost-core/src/plan.rs",
        summary: {
          lines: {count: 50, covered: -1, percent: -2, status: "measured"},
          regions: {count: 50, covered: 0, percent: 0, status: "measured"},
          functions: {count: 10, covered: 0, percent: 0, status: "measured"},
          branches: {count: 0, covered: 0, percent: null, status: "unmeasured"}
        }
      }
    ]
  ' "$linux_ws" >"$comp_ws"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$comp_ws"
  [ "$status" -eq 2 ]
  [[ "$output" == *'"status": "inconsistent_totals"'* ]]

  # Linux workspace cannot substitute for Apple workspace (target mismatch -> exit 4).
  jq '.target = "aarch64-apple-darwin"' "$linux_ws" >"$apple_ws"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$apple_ws"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Linux workspace cannot substitute for isolated profile (kind mismatch -> exit 4).
  jq '.kind = "profile"' "$linux_ws" >"$linux_prof"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$linux_ws" "$linux_prof"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Apple v1 baseline cannot substitute for v2 Linux workspace (schema mismatch -> exit 2).
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$frost_baseline" "$linux_ws"
  [ "$status" -eq 2 ]
  [[ "$output" == *'"status": "invalid_schema"'* ]]

  # Workspace compare with --allow-denominator-delta still rejects an offsetting 0/1 new library file.
  local bad_new_ws="$observe_root/linux-ws-new-bad.json"
  jq '
    .denominator_fingerprint = "fp-new" |
    .files[0].summary.lines.covered = 1060 | .files[0].summary.lines.count = 1100 |
    .files[0].summary.regions.covered = 1540 | .files[0].summary.regions.count = 1600 |
    .files[0].summary.functions.covered = 290 | .files[0].summary.functions.count = 300 |
    .totals.lines.covered = 1060 | .totals.lines.count = 1101 |
    .totals.regions.covered = 1540 | .totals.regions.count = 1601 |
    .totals.functions.covered = 290 | .totals.functions.count = 301 |
    .files += [{
      path: "crates/frost-core/src/new_uncovered.rs",
      summary: {
        lines: {count: 1, covered: 0, percent: 0, status: "measured"},
        regions: {count: 1, covered: 0, percent: 0, status: "measured"},
        functions: {count: 1, covered: 0, percent: 0, status: "measured"},
        branches: {count: 0, covered: 0, percent: null, status: "unmeasured"}
      }
    }]
  ' "$linux_ws" >"$bad_new_ws"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare --allow-denominator-delta "$linux_ws" "$bad_new_ws"
  [ "$status" -eq 1 ]
  [[ "$output" == *'"status": "new_file_below_threshold"'* ]]
}

@test "coverage-observe sanitize-raw and verify-archive strip host/worktree paths and reject absolute path leaks" {
  make_observe_fixture
  local dirty_raw="$observe_root/dirty-raw.json"
  local clean_raw="$observe_root/clean-raw.json"
  local leak_raw="$observe_root/leak-raw.json"
  cat >"$dirty_raw" <<'JSON'
{
  "type": "llvm.coverage.json.export",
  "version": "3.1.0",
  "cargo_llvm_cov": {
    "version": "0.9.3",
    "manifest_path": "/Users/dev@example.test/work/.ntm/worktrees/tasks/w1/Cargo.toml"
  },
  "data": [
    {
      "totals": {
        "lines": {"count": 100, "covered": 95},
        "functions": {"count": 10, "covered": 10},
        "regions": {"count": 120, "covered": 114},
        "branches": {"count": 0, "covered": 0}
      },
      "files": [
        {
          "filename": "/Users/dev@example.test/work/.ntm/worktrees/tasks/w1/crates/frost-core/src/read.rs",
          "summary": {
            "lines": {"count": 100, "covered": 95},
            "functions": {"count": 10, "covered": 10},
            "regions": {"count": 120, "covered": 114}
          }
        }
      ]
    }
  ]
}
JSON

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" verify-archive --raw "$dirty_raw"
  [ "$status" -eq 4 ]

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" sanitize-raw \
    --raw "$dirty_raw" --output "$clean_raw" --root "/Users/dev@example.test/work/.ntm/worktrees/tasks/w1"
  [ "$status" -eq 0 ]
  jq -e '
    .cargo_llvm_cov.manifest_path == "Cargo.toml" and
    .data[0].files[0].filename == "crates/frost-core/src/read.rs" and
    .data[0].totals.lines.covered == 95
  ' "$clean_raw"
  run grep -E '/Users/|\.ntm/worktrees' "$clean_raw"
  [ "$status" -ne 0 ]

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" verify-archive --raw "$clean_raw"
  [ "$status" -eq 0 ]

  # Foreign --root fallback still strips prefix to crates/<pkg>/src/... cleanly.
  local foreign_raw="$observe_root/foreign-clean-raw.json"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" sanitize-raw \
    --raw "$dirty_raw" --output "$foreign_raw" --root "/unrelated/other/checkout"
  [ "$status" -eq 0 ]
  jq -e '
    .cargo_llvm_cov.manifest_path == "Cargo.toml" and
    .data[0].files[0].filename == "crates/frost-core/src/read.rs"
  ' "$foreign_raw"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" verify-archive --raw "$foreign_raw"
  [ "$status" -eq 0 ]

  jq '.extra_note = "/Users/leak/private"' "$clean_raw" >"$leak_raw"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" sanitize-raw \
    --raw "$leak_raw" --output "$observe_root/should-not-exist.json"
  [ "$status" -eq 4 ]
  [ ! -e "$observe_root/should-not-exist.json" ]
}

@test "coverage-observe compare enforces matched scope, canonical resolved graph, denominator fingerprint, and exact ratio ratchet" {
  make_observe_fixture
  local base="$observe_root/base.json"
  local cand="$observe_root/cand.json"
  cat >"$base" <<'JSON'
{
  "schema": "frost-coverage-observation/v2",
  "kind": "profile",
  "profile": "lpm",
  "status": "measured",
  "tool_exit_code": 0,
  "target": "x86_64-unknown-linux-gnu",
  "rustc_commit": "abc123",
  "cargo_llvm_cov_version": "cargo-llvm-cov 0.9.3",
  "llvm_pair_scope": "bundled_llvm_tools",
  "llvm_cov_version": "LLVM version 23.1.1",
  "llvm_profdata_version": "LLVM version 23.1.1",
  "ignore_filename_regex": "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/",
  "effective_features": ["frost-collections/lpm"],
  "executed_test_selector": "profile_lpm_probe",
  "report_packages": ["frost-collections", "frost-core", "frost-domain", "frost-interval"],
  "resolved_feature_graph": [
    {"pkg": "frost-collections", "version": "v0.4.0", "source": "registry", "features": ["lpm"], "deps": ["frost-core@v0.4.0(registry)[alloc,domain]", "frost-interval@v0.4.0(registry)[alloc,lpm]"], "topology_verified": true},
    {"pkg": "frost-core", "version": "v0.4.0", "source": "registry", "features": ["alloc", "domain"], "deps": [], "topology_verified": true},
    {"pkg": "frost-interval", "version": "v0.4.0", "source": "registry", "features": ["alloc", "lpm"], "deps": ["frost-core@v0.4.0(registry)[alloc,domain]"], "topology_verified": true}
  ],
  "denominator_fingerprint": "fp-equal",
  "totals": {
    "lines": {"covered": 90, "count": 100},
    "regions": {"covered": 90, "count": 100},
    "functions": {"covered": 85, "count": 100},
    "branches": {"covered": 0, "count": 0}
  }
}
JSON
  cp "$base" "$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"status": "passed"'* ]]

  # W1-M25: Reordered resolved_feature_graph nodes and feature lists canonicalize equal -> pass.
  jq '.resolved_feature_graph = [
    {"pkg": "frost-interval", "version": "v0.4.0", "source": "registry", "features": ["lpm", "alloc"], "deps": ["frost-core@v0.4.0(registry)[alloc,domain]"], "topology_verified": true},
    {"pkg": "frost-core", "version": "v0.4.0", "source": "registry", "features": ["domain", "alloc"], "deps": [], "topology_verified": true},
    {"pkg": "frost-collections", "version": "v0.4.0", "source": "registry", "features": ["lpm"], "deps": ["frost-interval@v0.4.0(registry)[alloc,lpm]", "frost-core@v0.4.0(registry)[alloc,domain]"], "topology_verified": true}
  ]' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"status": "passed"'* ]]

  # W1-M25: Resolved dependency version drift (e.g. frost-core v0.4.1) -> exit 4 (scope_mismatch).
  jq '.resolved_feature_graph[1].version = "v0.4.1"' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # W1-M25: Resolved feature drift -> exit 4 (scope_mismatch).
  jq '.resolved_feature_graph[1].features += ["std"]' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Mismatched target -> exit 4 (scope_mismatch)
  jq '.target = "aarch64-apple-darwin"' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Mismatched LLVM tool version -> exit 4 (scope_mismatch)
  jq '.llvm_cov_version = "Homebrew LLVM version 23.1.7"' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Unresolved/unknown LLVM or compiler versions cannot compare equal -> exit 4 (scope_mismatch).
  local unk_a="$observe_root/unk-a.json"
  local unk_b="$observe_root/unk-b.json"
  jq '.llvm_cov_version = "unknown" | .llvm_profdata_version = "unknown"' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  jq '.rustc_commit = "unknown"' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Synthetic bundled / bundled:LLVM placeholders cannot compare equal -> exit 4 (scope_mismatch).
  jq '.llvm_cov_version = "bundled:LLVM 23.1.1" | .llvm_profdata_version = "bundled:LLVM 23.1.1"' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Graph nodes missing explicit source, deps, or topology_verified == true fail compare -> exit 4 (scope_mismatch).
  jq '.resolved_feature_graph |= map(del(.source))' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  jq '.resolved_feature_graph |= map(del(.deps))' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  jq '.resolved_feature_graph |= map(.topology_verified = false)' "$base" >"$unk_a"
  cp "$unk_a" "$unk_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$unk_a" "$unk_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Same package name/version/features from registry vs Git source -> exit 4 (scope_mismatch).
  local git_src="$observe_root/git-src.json"
  jq '.resolved_feature_graph[1].source = "https://github.com/example/frost?rev=deadbeef#deadbeef"' "$base" >"$git_src"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$git_src"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Same nodes with different dependency edge topology -> exit 4 (scope_mismatch).
  local topo_a="$observe_root/topo-a.json"
  local topo_b="$observe_root/topo-b.json"
  jq '.resolved_feature_graph[0].deps = ["frost-core@v0.4.0(registry)[alloc,domain]"] | .resolved_feature_graph[1].deps = ["frost-interval@v0.4.0(registry)[alloc,lpm]"]' "$base" >"$topo_a"
  jq '.resolved_feature_graph[0].deps = ["frost-core@v0.4.0(registry)[alloc,domain]", "frost-interval@v0.4.0(registry)[alloc,lpm]"] | .resolved_feature_graph[1].deps = []' "$base" >"$topo_b"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$topo_a" "$topo_b"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # End-to-end cargo tree parser distinguishes registry vs Git revision sources and edge topology.
  local raw_tree_ws="$observe_root/tree-ws-raw.json"
  local tree_receipt="$observe_root/tree-receipt.json"
  local tree_reg="$observe_root/tree-reg.txt"
  local tree_git="$observe_root/tree-git.txt"
  local tree_edge="$observe_root/tree-edge.txt"
  local obs_reg="$observe_root/obs-reg.json"
  local obs_git="$observe_root/obs-git.json"
  local obs_edge="$observe_root/obs-edge.json"
  cat >"$raw_tree_ws" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 100, "covered": 95},
        "functions": {"count": 10, "covered": 10},
        "regions": {"count": 120, "covered": 114},
        "branches": {"count": 0, "covered": 0}
      },
      "files": [
        {
          "filename": "crates/frost-core/src/read.rs",
          "summary": {
            "lines": {"count": 100, "covered": 95},
            "functions": {"count": 10, "covered": 10},
            "regions": {"count": 120, "covered": 114}
          }
        }
      ]
    }
  ]
}
JSON
  local tree_raw_sha=""
  if command -v sha256sum >/dev/null 2>&1; then
    tree_raw_sha=$(sha256sum "$raw_tree_ws")
  else
    tree_raw_sha=$(shasum -a 256 "$raw_tree_ws")
  fi
  tree_raw_sha=${tree_raw_sha%% *}
  jq -n --arg sha "$tree_raw_sha" '{
    schema: "frost-coverage-scope/v1",
    host_target: "x86_64-unknown-linux-gnu",
    host_triple: "x86_64-unknown-linux-gnu",
    toolchain_version: "1.99.1",
    rustc_commit: "58cf8f9c35b355199727627d07ae34a4e2846d67",
    tool_version: "cargo-llvm-cov 0.9.3",
    llvm_pair_scope: "bundled_llvm_tools",
    llvm_cov_version: "LLVM version 23.1.1",
    llvm_profdata_version: "LLVM version 23.1.1",
    source_revision: "1ab66156d7f5298ddf8b853662ca2c51c6fb5d39",
    source_dirty: false,
    features: "all-features",
    ignore_filename_regex: "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/",
    command_argv: ["cargo", "llvm-cov", "--workspace", "--all-features", "--locked"],
    raw_summary_sha256: $sha,
    tool_exit_code: 0
  }' >"$tree_receipt"
  printf '%s\n' \
    '0frost-collections v0.4.0 [std]' \
    '1demo v1.0.0 []' \
    '2leaf v0.1.0 []' >"$tree_reg"
  printf '%s\n' \
    '0frost-collections v0.4.0 [std]' \
    '1demo v1.0.0 (https://github.com/example/demo?rev=abc#abc) []' \
    '2leaf v0.1.0 []' >"$tree_git"
  printf '%s\n' \
    '0frost-collections v0.4.0 [std]' \
    '1demo v1.0.0 []' \
    '1leaf v0.1.0 []' >"$tree_edge"

  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$tree_receipt" --tree-file "$tree_reg" --output "$obs_reg"
  [ "$status" -eq 0 ]
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$tree_receipt" --tree-file "$tree_git" --output "$obs_git"
  [ "$status" -eq 0 ]
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$tree_receipt" --tree-file "$tree_edge" --output "$obs_edge"
  [ "$status" -eq 0 ]

  # Bind each tree's own producer receipt digest so compare tests source and topology drift directly.
  local reg_sha git_sha edge_sha
  reg_sha=$(jq -r '.resolved_graph_sha256' "$obs_reg")
  git_sha=$(jq -r '.resolved_graph_sha256' "$obs_git")
  edge_sha=$(jq -r '.resolved_graph_sha256' "$obs_edge")
  local reg_receipt="$observe_root/tree-receipt-reg.json"
  local git_receipt="$observe_root/tree-receipt-git.json"
  local edge_receipt="$observe_root/tree-receipt-edge.json"
  jq --arg g "$reg_sha" '.resolved_graph_sha256 = $g' "$tree_receipt" >"$reg_receipt"
  jq --arg g "$git_sha" '.resolved_graph_sha256 = $g' "$tree_receipt" >"$git_receipt"
  jq --arg g "$edge_sha" '.resolved_graph_sha256 = $g' "$tree_receipt" >"$edge_receipt"

  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$reg_receipt" --tree-file "$tree_reg" --output "$obs_reg"
  [ "$status" -eq 0 ]
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$git_receipt" --tree-file "$tree_git" --output "$obs_git"
  [ "$status" -eq 0 ]
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$edge_receipt" --tree-file "$tree_edge" --output "$obs_edge"
  [ "$status" -eq 0 ]

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$obs_reg" "$obs_reg"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"status": "passed"'* ]]

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$obs_reg" "$obs_git"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$obs_reg" "$obs_edge"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

  # Flat cargo tree file without numeric depth prefixes is rejected by validate-workspace (exit 4).
  local tree_flat="$observe_root/tree-flat.txt"
  printf '%s\n' \
    'frost-collections v0.4.0 [std]' \
    'demo v1.0.0 []' \
    'leaf v0.1.0 []' >"$tree_flat"
  FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-workspace --raw "$raw_tree_ws" --producer-receipt "$tree_receipt" --tree-file "$tree_flat" --output "$observe_root/obs-flat.json"
  [ "$status" -eq 4 ]

  # Unexplained denominator drift -> exit 5 (denominator_mismatch)
  jq '.denominator_fingerprint = "fp-changed"' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 5 ]
  [[ "$output" == *'"status": "denominator_mismatch"'* ]]

  # Regressed ratio -> exit 1
  jq '.totals.lines.covered = 89' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 1 ]
  [[ "$output" == *'"status": "regressed"'* ]]
}

@test "make coverage and coverage-gate treat failing git status as dirty and never synthesize bundled LLVM versions" {
  local git_fail="$BATS_TEST_TMPDIR/git-status-fail"
  cat >"$git_fail" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
while [[ ${1:-} == -C ]]; do
  shift 2
done
case ${1:-} in
  rev-parse)
    printf '98f50c19f8437b49f0cf99c85bf179b953a0509b\n'
    exit 0
    ;;
  status)
    exit 128
    ;;
  *)
    exit 1
    ;;
esac
STUB
  local rustc_with_llvm="$BATS_TEST_TMPDIR/rustc-with-llvm"
  cat >"$rustc_with_llvm" <<STUB
#!/usr/bin/env bash
if [[ \${1:-} == --print && \${2:-} == sysroot ]]; then
  printf '%s\n' "$BATS_TEST_TMPDIR/empty-sysroot"
  exit 0
fi
printf 'rustc 1.99.1\nrelease: 1.99.1\ncommit-hash: %s\nhost: %s\nLLVM version: 23.1.1\n' \
  "\$FROST_COVERAGE_COMMIT" "\$FROST_COVERAGE_HOST"
STUB
  chmod +x "$git_fail" "$rustc_with_llvm"

  LLVM_COV="" LLVM_PROFDATA="" RUSTC="$rustc_with_llvm" \
    run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" "GIT=$git_fail" coverage
  [ "$status" -eq 0 ]
  jq -e '
    .source_revision == "98f50c19f8437b49f0cf99c85bf179b953a0509b" and
    .source_dirty == true and
    .llvm_pair_scope == "bundled_llvm_tools" and
    .llvm_cov_version == "unknown" and
    .llvm_profdata_version == "unknown"
  ' "$frost_fixture/target/coverage/scope-metadata.json"

  LLVM_COV="" LLVM_PROFDATA="" RUSTC="$rustc_with_llvm" \
    run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" "GIT=$git_fail" coverage-gate
  [ "$status" -eq 0 ]
  jq -e '
    .source_revision == "98f50c19f8437b49f0cf99c85bf179b953a0509b" and
    .source_dirty == true and
    .llvm_pair_scope == "bundled_llvm_tools" and
    .llvm_cov_version == "unknown" and
    .llvm_profdata_version == "unknown"
  ' "$frost_fixture/target/coverage/scope-metadata.json"

  # coverage-observe.sh collect_env_metadata + validate_llvm_pair behave identically.
  make_observe_fixture
  local raw="$observe_root/branch-git-fail.json"
  local obs="$observe_root/branch-git-fail-obs.json"
  cat >"$raw" <<'JSON'
{
  "data": [
    {
      "totals": {
        "lines": {"count": 100, "covered": 92},
        "functions": {"count": 20, "covered": 18},
        "regions": {"count": 150, "covered": 140},
        "branches": {"count": 40, "covered": 30}
      },
      "files": [
        {
          "filename": "crates/frost-core/src/plan.rs",
          "summary": {
            "lines": {"count": 100, "covered": 92},
            "functions": {"count": 20, "covered": 18},
            "regions": {"count": 150, "covered": 140},
            "branches": {"count": 40, "covered": 30}
          }
        }
      ]
    }
  ]
}
JSON
  LLVM_COV="" LLVM_PROFDATA="" RUSTC="$rustc_with_llvm" GIT="$git_fail" \
    FROST_REPO_ROOT="$observe_root" CARGO="$frost_cargo" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    validate-branch --raw "$raw" --output "$obs"
  [ "$status" -eq 0 ]
  jq -e '
    .source_revision == "98f50c19f8437b49f0cf99c85bf179b953a0509b" and
    .source_dirty == true and
    .llvm_pair_scope == "bundled_llvm_tools" and
    .llvm_cov_version == "unknown" and
    .llvm_profdata_version == "unknown"
  ' "$obs"
}

@test "coverage ratchet fails closed when archived baseline is missing, mismatched, or unpaired" {
  local archive_rel
  archive_rel=$(jq -r '.raw_summary_location' "$frost_baseline")
  local archive_abs="$frost_fixture/$archive_rel"
  local archive_bak="$BATS_TEST_TMPDIR/archive.bak.json"
  cp "$archive_abs" "$archive_bak"

  # Missing archived baseline file fails closed.
  rm "$archive_abs"
  run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'archived baseline summary missing'* ]]

  # Restored archive with mismatched raw_summary_sha256 fails closed.
  cp "$archive_bak" "$archive_abs"
  local base_bak="$BATS_TEST_TMPDIR/baseline.bak.json"
  cp "$frost_baseline" "$base_bak"
  jq '.raw_summary_sha256 = "0000000000000000000000000000000000000000000000000000000000000000"' \
    "$base_bak" >"$frost_baseline"
  run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'disagrees with baseline-coverage.json'* ]]

  # Missing raw_summary_sha256 fails closed.
  jq 'del(.raw_summary_sha256)' "$base_bak" >"$frost_baseline"
  run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'must declare both raw_summary_location and raw_summary_sha256'* ]]

  # Missing raw_summary_location fails closed.
  jq 'del(.raw_summary_location)' "$base_bak" >"$frost_baseline"
  run_coverage_gate
  [ "$status" -ne 0 ]
  [[ "$output" == *'must declare both raw_summary_location and raw_summary_sha256'* ]]
}
