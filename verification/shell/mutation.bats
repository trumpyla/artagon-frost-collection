#!/usr/bin/env bats
# Target: scripts/mutation-baseline.sh under Bash 3.2+ with jq.
# Cargo is replaced by inert stubs; these tests verify deterministic sharding,
# score math, timeout-inconclusive promotion rules, and strict waiver schemas.

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  mut_root="$BATS_TEST_TMPDIR/mutation with spaces"
  mut_bin="$BATS_TEST_TMPDIR/bin with spaces"
  mkdir -p "$mut_root/scripts" "$mut_root/.config" "$mut_root/verification/mutation" "$mut_bin"
  cp "$BATS_TEST_DIRNAME/../../scripts/mutation-baseline.sh" "$mut_root/scripts/mutation-baseline.sh"
  cp "$BATS_TEST_DIRNAME/../../.config/mutants.toml" "$mut_root/.config/mutants.toml"
  cp "$BATS_TEST_DIRNAME/../mutation/priority-shards.json" "$mut_root/verification/mutation/priority-shards.json"
  cp "$BATS_TEST_DIRNAME/../mutation/survivor-triage.json" "$mut_root/verification/mutation/survivor-triage.json"
  printf 'lock-v1\n' >"$mut_root/Cargo.lock"
  chmod +x "$mut_root/scripts/mutation-baseline.sh"

  export RUSTC="$mut_bin/rustc-stub"
  cat >"$RUSTC" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: x86_64-unknown-linux-gnu\n'
STUB
  chmod +x "$RUSTC"

  export CARGO="$mut_bin/cargo-stub"
  cat >"$CARGO" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == --version ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == mutants && ${2:-} == --version ]]; then
  if [[ ${STUB_MUTANTS_MISSING:-0} == 1 ]]; then
    exit 101
  fi
  printf 'cargo-mutants 25.3.1\n'
  exit 0
fi
if [[ ${1:-} != mutants ]]; then
  exit 64
fi
[[ ${RUST_TEST_THREADS:-} == 1 ]]
[[ ${PROPTEST_RNG_SEED:-} == 279 ]]
[[ -z ${RUSTC_WRAPPER:-} ]]
[[ -z ${RUSTC_WORKSPACE_WRAPPER:-} ]]
[[ ${KACHE_DISABLED:-} == 1 ]]
out_dir=""
saw_cargo_tool=0
saw_workspace=0
saw_no_shuffle=0
saw_jobs_1=0
while [[ $# -gt 0 ]]; do
  case $1 in
    --test-tool)
      [[ ${2:-} == cargo ]] && saw_cargo_tool=1
      shift 2
      ;;
    --test-workspace=true)
      saw_workspace=1
      shift
      ;;
    --no-shuffle)
      saw_no_shuffle=1
      shift
      ;;
    --jobs)
      [[ ${2:-} == 1 ]] && saw_jobs_1=1
      shift 2
      ;;
    --output)
      out_dir=${2:-}
      shift 2
      ;;
    *)
      shift
      ;;
  esac
done
((saw_cargo_tool == 1 && saw_workspace == 1 && saw_no_shuffle == 1 && saw_jobs_1 == 1))
mkdir -p "$out_dir"
if [[ -n ${STUB_OUTCOMES_JSON:-} ]]; then
  printf '%s\n' "$STUB_OUTCOMES_JSON" >"$out_dir/outcomes.json"
fi
exit "${STUB_MUTANTS_EXIT:-0}"
STUB
  chmod +x "$CARGO"
}

write_shard_obs() {
  local dest=$1 shard=$2 caught=$3 missed=$4 timeout=$5 unviable=$6 rev=${7:-deadbeef}
  local total=$((caught + missed + timeout + unviable))
  local mutants_json="[]"
  if ((timeout > 0)); then
    # shellcheck disable=SC2016
    mutants_json=$(jq -n --arg shard "$shard" --argjson n "$timeout" '
      [range(0; $n) | {
        mutant_id: ($shard + ":timeout:" + tostring),
        file: ("crates/" + $shard + "/src/lib.rs"),
        symbol: "op",
        line: 10,
        column: 1,
        replacement: "true",
        outcome: "timeout",
        phase: "test"
      }]
    ')
  fi
  # shellcheck disable=SC2016
  jq -n \
    --arg shard "$shard" \
    --arg rev "$rev" \
    --argjson caught "$caught" \
    --argjson missed "$missed" \
    --argjson timeout "$timeout" \
    --argjson unviable "$unviable" \
    --argjson total "$total" \
    --argjson mutants "$mutants_json" \
    '{
      schema: "frost-mutation-shard/v1",
      shard: $shard,
      package: ("frost-" + $shard),
      selected_files: [("crates/frost-" + $shard + "/src/lib.rs")],
      status: "valid",
      reason: null,
      source_revision: $rev,
      source_dirty: false,
      observed_at: "2026-12-09T00:00:00Z",
      target: "x86_64-unknown-linux-gnu",
      rustc_version: "rustc 1.99.1",
      cargo_version: "cargo 1.99.1",
      cargo_mutants_version: "cargo-mutants 25.3.1",
      lockfile_sha256: "locksha",
      config_sha256: "cfgsha",
      test_env: {RUST_TEST_THREADS: "1", PROPTEST_RNG_SEED: "279"},
      argv: ["cargo", "mutants"],
      timeout_policy: "max(30s, 3 * baseline_test_time)",
      baseline: {status: "passed", duration_secs: 12.0, effective_timeout_secs: 36.0},
      raw_exit_code: 0,
      raw_outcomes: {path: "outcomes.json", sha256: "outsha"},
      counts: {
        caught: $caught,
        missed: $missed,
        timeout: $timeout,
        unviable: $unviable,
        total_mutants: $total
      },
      mutants: $mutants
    }' >"$dest"
}

@test "mutation-baseline list-shards returns the 5 deterministic priority shards" {
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" list-shards
  [ "$status" -eq 0 ]
  local expected
  expected=$(printf '%s\n' buf publication set-ops plan integer-policy)
  [ "$output" = "$expected" ]
}

@test "mutation-baseline run-shard enforces deterministic flags, accepts exit 2/3 with passing baseline, and rejects exit 4" {
  local outcomes_ok
  outcomes_ok=$(
    cat <<'JSON'
{
  "outcomes": [
    {"scenario": "Baseline", "summary": "Success", "phase_results": [{"duration": 12.5}]},
    {"scenario": {"Mutant": {"file": "crates/frost-buf/src/buf.rs", "span": {"start": {"line": 57, "column": 5}}, "function": {"function_name": "push"}, "replacement": "()"}}, "summary": "CaughtMutant", "phase_results": [{"duration": 4.0}]},
    {"scenario": {"Mutant": {"file": "crates/frost-buf/src/buf.rs", "span": {"start": {"line": 80, "column": 5}}, "function": {"function_name": "pop"}, "replacement": "None"}}, "summary": "MissedMutant", "phase_results": [{"duration": 4.0}]}
  ]
}
JSON
  )

  STUB_OUTCOMES_JSON="$outcomes_ok" STUB_MUTANTS_EXIT=2 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out"
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-mutation-shard/v1" and
    .shard == "buf" and
    .status == "valid" and
    .baseline.status == "passed" and
    .baseline.effective_timeout_secs == 37.5 and
    .raw_exit_code == 2 and
    .counts.caught == 1 and
    .counts.missed == 1 and
    .counts.total_mutants == 2
  ' "$mut_root/out/buf/shard-observation.json"

  # Infrastructure exit 4 invalidates shard even if outcomes exist.
  STUB_OUTCOMES_JSON="$outcomes_ok" STUB_MUTANTS_EXIT=4 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out-infra"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "tool_infrastructure_failure" and .raw_exit_code == 4' \
    "$mut_root/out-infra/buf/shard-observation.json"

  # Missing cargo-mutants fails closed.
  STUB_MUTANTS_MISSING=1 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out-missing"
  [ "$status" -eq 1 ]

  # Unknown shard fails closed with exit 2.
  FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard unknown-shard --output-dir "$mut_root/out-unknown"
  [ "$status" -eq 2 ]
}

@test "mutation-baseline invalidates a shard whose unmutated baseline failed" {
  local outcomes_fail
  outcomes_fail=$(
    cat <<'JSON'
{
  "outcomes": [
    {"scenario": "Baseline", "summary": "Failure", "phase_results": [{"duration": 2.0}]}
  ]
}
JSON
  )
  STUB_OUTCOMES_JSON="$outcomes_fail" STUB_MUTANTS_EXIT=2 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard plan --output-dir "$mut_root/out-base-fail"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "baseline_failed" and .baseline.status == "failed"' \
    "$mut_root/out-base-fail/plan/shard-observation.json"
}

@test "mutation-baseline aggregate keeps 99/100 score but marks promotion inconclusive with 100 unclassified timeouts" {
  local dir="$mut_root/shards-99-1-100"
  mkdir -p "$dir"
  write_shard_obs "$dir/buf.json" buf 20 0 20 2
  write_shard_obs "$dir/pub.json" publication 20 0 20 1
  write_shard_obs "$dir/set.json" set-ops 20 0 20 0
  write_shard_obs "$dir/plan.json" plan 20 1 20 3
  write_shard_obs "$dir/pol.json" integer-policy 19 0 20 4

  local agg_out="$dir/baseline-mutation.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-mutation-observation/v1" and
    .counts.caught == 99 and
    .counts.missed == 1 and
    .counts.timeout == 100 and
    .counts.unviable == 10 and
    .score.numerator == 99 and
    .score.denominator == 100 and
    .score.ratio == 0.99 and
    .score.percent == 99 and
    .promotion.status == "inconclusive" and
    .promotion.unclassified_timeout_count == 100 and
    (.promotion.reasons | index("unclassified_timeouts_present") != null)
  ' "$agg_out"
}

@test "mutation-baseline aggregate advances promotion once timeouts are classified with valid waivers" {
  local dir="$mut_root/shards-classified"
  mkdir -p "$dir"
  write_shard_obs "$dir/buf.json" buf 10 0 1 0
  write_shard_obs "$dir/pub.json" publication 10 0 0 0
  write_shard_obs "$dir/set.json" set-ops 10 0 0 0
  write_shard_obs "$dir/plan.json" plan 10 0 0 0
  write_shard_obs "$dir/pol.json" integer-policy 10 0 0 0

  local triage="$dir/triage.json"
  cat >"$triage" <<'JSON'
{
  "schema": "frost-mutation-triage/v2",
  "triaged_survivors": [],
  "triaged_timeouts": [
    {
      "mutant_id": "buf:timeout:0",
      "disposition": "timeout-slow-test",
      "scope": "crates/frost-buf/src/buf.rs::push",
      "rationale": "Exhaustive 32-bit model test exceeded 30s multiplier under mutation.",
      "evidence": "Reproduced in phase=test at limit=36s; terminates cleanly at 42s.",
      "owner": "frost-maintainers",
      "tracker": "frost-wou.8",
      "review_date": "2026-12-09",
      "expiry_date": "2027-03-09",
      "recheck_trigger": "Re-evaluate when frost-buf exhaustive test suite is sharded.",
      "status": "waived"
    }
  ]
}
JSON

  local agg_out="$dir/baseline-mutation.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$triage" --as-of 2026-12-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '
    .score.ratio == 1 and
    .promotion.status == "ready_for_review" and
    .promotion.unclassified_timeout_count == 0 and
    .promotion.expired_waiver_count == 0
  ' "$agg_out"

  # Past expiry_date blocks promotion.
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$triage" --as-of 2027-03-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.promotion.status == "blocked_expired_waivers" and .promotion.expired_waiver_count == 1' "$agg_out"
}

@test "mutation-baseline aggregate handles zero denominator, malformed counts, duplicate shards, and incomplete shards" {
  local dir="$mut_root/shards-edge"
  mkdir -p "$dir"
  write_shard_obs "$dir/buf.json" buf 0 0 0 5
  write_shard_obs "$dir/pub.json" publication 0 0 0 2
  write_shard_obs "$dir/set.json" set-ops 0 0 0 1
  write_shard_obs "$dir/plan.json" plan 0 0 0 0
  write_shard_obs "$dir/pol.json" integer-policy 0 0 0 0

  # Zero score denominator yields null ratio/percent and inconclusive promotion.
  local agg_out="$dir/zero-denom.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.score.denominator == 0 and .score.ratio == null and .score.percent == null and .promotion.status == "inconclusive"' "$agg_out"

  # Duplicate shard rejected with exit 4.
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$dir/dup.json" \
    "$dir/buf.json" "$dir/buf.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 4 ]

  # Incomplete shard set rejected with exit 4.
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$dir/inc.json" \
    "$dir/buf.json" "$dir/pub.json"
  [ "$status" -eq 4 ]

  # Malformed raw counts rejected with exit 4.
  jq '.counts.total_mutants = 999' "$dir/buf.json" >"$dir/bad-buf.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$dir/bad.json" \
    "$dir/bad-buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 4 ]
}

@test "mutation-baseline check-triage validates checked-in triage v2 and rejects incomplete or expired waivers" {
  # Checked-in empty ledger passes cleanly.
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$mut_root/verification/mutation/survivor-triage.json"
  [ "$status" -eq 0 ]
  [[ "$output" == *'"valid": true'* ]]

  # Missing expiry_date on waiver fails with exit 2.
  local bad_waiver="$mut_root/bad-waiver.json"
  cat >"$bad_waiver" <<'JSON'
{
  "schema": "frost-mutation-triage/v2",
  "triaged_survivors": [
    {
      "mutant_id": "plan:1",
      "disposition": "equivalent-mutant",
      "scope": "crates/frost-core/src/plan.rs",
      "rationale": "Identical branch outcome.",
      "owner": "frost-maintainers",
      "tracker": "frost-wou.8",
      "review_date": "2026-12-09"
    }
  ],
  "triaged_timeouts": []
}
JSON
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$bad_waiver"
  [ "$status" -eq 2 ]

  # Expired waiver fails with exit 3.
  local expired_waiver="$mut_root/expired-waiver.json"
  jq '.triaged_survivors[0].expiry_date = "2026-12-01" | .triaged_survivors[0].review_date = "2026-11-01"' \
    "$bad_waiver" >"$expired_waiver"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$expired_waiver"
  [ "$status" -eq 3 ]
}
