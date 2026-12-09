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
  mkdir -p "${frost_baseline%/*}"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$frost_fixture/Makefile"
  cp "$BATS_TEST_DIRNAME/../crate-standards-validation/baseline-coverage.json" "$frost_baseline"
  export FROST_COVERAGE_HOST=aarch64-apple-darwin
  export FROST_COVERAGE_TOOL_VERSION=0.9.3
  export FROST_COVERAGE_EXIT=0
  export FROST_COVERAGE_JSON
  FROST_COVERAGE_JSON=$(jq '{data:[{totals:.totals}]}' "$frost_baseline")
  unset CARGO_BUILD_TARGET RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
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
    printf '%s\n' "$FROST_COVERAGE_JSON" >"$2"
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
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: %s\n' "$FROST_COVERAGE_HOST"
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
    .ratchet_mode == "scoped_exact_ratchet_enforced"' \
    "$frost_fixture/target/coverage/scope-metadata.json"
}

@test "coverage ratchet rejects a decrease still above the portable floor" {
  FROST_COVERAGE_JSON=$(printf '%s\n' "$FROST_COVERAGE_JSON" | jq '
    .data[0].totals.lines.covered -= 1 |
    .data[0].totals.lines.percent =
      (.data[0].totals.lines.covered * 100 / .data[0].totals.lines.count)')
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

  local ok_tree ok_json
  ok_tree=$(printf '%s\n' \
    'frost-collections v0.4.0 [succinct]' \
    'frost-core v0.4.0 [alloc,domain]' \
    'frost-domain v0.4.0 [alloc]' \
    'frost-integer v0.4.0 [alloc,succinct]' \
    'frost-test-support v0.4.0 []')
  ok_json=$(cat <<JSON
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
  )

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
    'frost-collections v0.4.0 [succinct]' \
    'frost-core v0.4.0 [alloc,std]' \
    'frost-integer v0.4.0 [alloc,int-set,succinct]')
  STUB_TREE_OUTPUT="$bad_tree" STUB_COV_JSON="$ok_json" \
    FROST_REPO_ROOT="$observe_root" CARGO="$cargo_prof" \
    run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" \
    profile succinct --output-dir "$observe_root/p-bad-tree" --target-dir "$observe_root/p-tgt"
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
}

@test "coverage-observe compare enforces matched scope, denominator fingerprint, and exact ratio ratchet" {
  make_observe_fixture
  local base="$observe_root/base.json"
  local cand="$observe_root/cand.json"
  cat >"$base" <<'JSON'
{
  "schema": "frost-coverage-observation/v2",
  "kind": "profile",
  "profile": "lpm",
  "status": "measured",
  "target": "x86_64-unknown-linux-gnu",
  "rustc_commit": "abc123",
  "cargo_llvm_cov_version": "cargo-llvm-cov 0.9.3",
  "llvm_pair_scope": "bundled_llvm_tools",
  "llvm_cov_version": "bundled",
  "llvm_profdata_version": "bundled",
  "ignore_filename_regex": "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/",
  "effective_features": ["frost-collections/lpm"],
  "executed_test_selector": "profile_lpm_probe",
  "report_packages": ["frost-collections", "frost-core", "frost-domain", "frost-interval"],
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

  # Mismatched target -> exit 4 (scope_mismatch)
  jq '.target = "aarch64-apple-darwin"' "$base" >"$cand"
  run "$frost_bash" "$observe_root/scripts/coverage-observe.sh" compare "$base" "$cand"
  [ "$status" -eq 4 ]
  [[ "$output" == *'"status": "scope_mismatch"'* ]]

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
