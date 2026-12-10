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
  # shellcheck disable=SC2016
  mutants_json=$(jq -n \
    --arg shard "$shard" \
    --argjson caught "$caught" \
    --argjson missed "$missed" \
    --argjson timeout "$timeout" \
    --argjson unviable "$unviable" '
    [range(0; $caught) | {
      mutant_id: ($shard + ":caught:" + tostring),
      source_anchor: ("crates/frost-" + $shard + "/src/lib.rs:1:1:op:caught:" + tostring),
      file: ("crates/frost-" + $shard + "/src/lib.rs"),
      symbol: "op",
      line: 1,
      column: 1,
      replacement: "false",
      outcome: "caught",
      phase: "Test",
      process_status: "Failure"
    }]
    + [range(0; $missed) | {
      mutant_id: ($shard + ":missed:" + tostring),
      source_anchor: ("crates/frost-" + $shard + "/src/lib.rs:5:1:op:missed:" + tostring),
      file: ("crates/frost-" + $shard + "/src/lib.rs"),
      symbol: "op",
      line: 5,
      column: 1,
      replacement: "true",
      outcome: "missed",
      phase: "Test",
      process_status: "Success"
    }]
    + [range(0; $timeout) | {
      mutant_id: ($shard + ":timeout:" + tostring),
      source_anchor: ("crates/frost-" + $shard + "/src/lib.rs:10:1:op:timeout:" + tostring),
      file: ("crates/frost-" + $shard + "/src/lib.rs"),
      symbol: "op",
      line: 10,
      column: 1,
      replacement: "true",
      outcome: "timeout",
      phase: "Test",
      process_status: "Timeout"
    }]
    + [range(0; $unviable) | {
      mutant_id: ($shard + ":unviable:" + tostring),
      source_anchor: ("crates/frost-" + $shard + "/src/lib.rs:15:1:op:unviable:" + tostring),
      file: ("crates/frost-" + $shard + "/src/lib.rs"),
      symbol: "op",
      line: 15,
      column: 1,
      replacement: "()",
      outcome: "unviable",
      phase: "Build",
      process_status: "Failure"
    }]
  ')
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
      timeout_policy: "max(30s, ceil(3 * baseline_test_time))",
      baseline: {status: "passed", duration_secs: 12.0, test_duration_secs: 12.0, total_duration_secs: 20.0, effective_timeout_secs: 36},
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

@test "mutation-baseline run-shard enforces deterministic flags, computes Test-phase timeout with ceiling, separates phase/process_status, and rejects exit 4" {
  local outcomes_ok
  outcomes_ok=$(
    cat <<'JSON'
{
  "outcomes": [
    {
      "scenario": "Baseline",
      "summary": "Success",
      "phase_results": [
        {"phase": "Build", "duration": 20.0, "process_status": "Success"},
        {"phase": "Test", "duration": 12.5, "process_status": "Success"}
      ]
    },
    {
      "scenario": {"Mutant": {"file": "crates/frost-buf/src/buf.rs", "span": {"start": {"line": 57, "column": 5}}, "function": {"function_name": "push"}, "replacement": "()"}},
      "summary": "CaughtMutant",
      "phase_results": [{"phase": "Test", "duration": 4.0, "process_status": "Failure"}]
    },
    {
      "scenario": {"Mutant": {"file": "crates/frost-buf/src/buf.rs", "span": {"start": {"line": 80, "column": 5}}, "function": {"function_name": "pop"}, "replacement": "None"}},
      "summary": "Timeout",
      "phase_results": [{"phase": "Test", "duration": 38.0, "process_status": "Timeout"}]
    }
  ]
}
JSON
  )

  STUB_OUTCOMES_JSON="$outcomes_ok" STUB_MUTANTS_EXIT=3 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out"
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-mutation-shard/v1" and
    .shard == "buf" and
    .status == "valid" and
    .baseline.status == "passed" and
    .baseline.test_duration_secs == 12.5 and
    .baseline.total_duration_secs == 32.5 and
    .baseline.effective_timeout_secs == 38 and
    .raw_exit_code == 3 and
    .counts.caught == 1 and
    .counts.timeout == 1 and
    .counts.total_mutants == 2 and
    .mutants[1].phase == "Test" and
    .mutants[1].process_status == "Timeout" and
    (.mutants[1].source_anchor | length > 0)
  ' "$mut_root/out/buf/shard-observation.json"

  # W1-M22: Build=20s + Test=5s must apply 30s floor to Test phase alone (30s, not 75s).
  local outcomes_floor
  outcomes_floor=$(
    cat <<'JSON'
{
  "outcomes": [
    {
      "scenario": "Baseline",
      "summary": "Success",
      "phase_results": [
        {"phase": "Build", "duration": 20.0, "process_status": "Success"},
        {"phase": "Test", "duration": 5.0, "process_status": "Success"}
      ]
    }
  ]
}
JSON
  )
  STUB_OUTCOMES_JSON="$outcomes_floor" STUB_MUTANTS_EXIT=0 FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out-floor"
  [ "$status" -eq 0 ]
  jq -e '.baseline.test_duration_secs == 5 and .baseline.effective_timeout_secs == 30' \
    "$mut_root/out-floor/buf/shard-observation.json"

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
      "source_revision": "deadbeef",
      "mutant_id": "buf:timeout:0",
      "source_anchor": "crates/frost-buf/src/lib.rs:10:1:op:timeout:0",
      "phase": "Test",
      "disposition": "timeout-slow-test",
      "scope": "crates/frost-buf/src/buf.rs::push",
      "rationale": "Exhaustive 32-bit model test exceeded 30s multiplier under mutation.",
      "evidence": "Reproduced in phase=Test at limit=36s; terminates cleanly at 42s.",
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

  # W1-H5: Stale timeout classification from an older source_revision must NOT approve a new revision timeout.
  local stale_rev_triage="$dir/triage-stale-rev.json"
  jq '.triaged_timeouts[0].source_revision = "oldrev000"' "$triage" >"$stale_rev_triage"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$stale_rev_triage" --as-of 2026-12-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.promotion.status == "inconclusive" and .promotion.unclassified_timeout_count == 1' "$agg_out"

  # W1-H5: Mismatched source_anchor on same revision must NOT approve the timeout.
  local stale_anchor_triage="$dir/triage-stale-anchor.json"
  jq '.triaged_timeouts[0].source_anchor = "crates/frost-buf/src/lib.rs:99:1:different"' "$triage" >"$stale_anchor_triage"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$stale_anchor_triage" --as-of 2026-12-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.promotion.status == "inconclusive" and .promotion.unclassified_timeout_count == 1' "$agg_out"

  # W1-H5: Unrelated-revision timeout-infrastructure entry must NOT invalidate current aggregate.
  local unrelated_infra_triage="$dir/triage-unrelated-infra.json"
  jq '.triaged_timeouts += [{
    source_revision: "unrelatedrev",
    mutant_id: "plan:timeout:9",
    source_anchor: "crates/frost-plan/src/lib.rs:9:1:op",
    phase: "Build",
    disposition: "timeout-infrastructure",
    status: "invalidated"
  }]' "$triage" >"$unrelated_infra_triage"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$unrelated_infra_triage" --as-of 2026-12-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.promotion.status == "ready_for_review" and .promotion.infrastructure_timeout_count == 0' "$agg_out"

  # W1-H5: Matching current-revision timeout-infrastructure DOES invalidate the aggregate.
  local matched_infra_triage="$dir/triage-matched-infra.json"
  jq '.triaged_timeouts[0].disposition = "timeout-infrastructure" | .triaged_timeouts[0].status = "invalidated"' \
    "$triage" >"$matched_infra_triage"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$matched_infra_triage" --as-of 2026-12-10 \
    "$dir/buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '.promotion.status == "invalid_infrastructure_timeout" and .promotion.infrastructure_timeout_count == 1' "$agg_out"

  # Retire ID-count fallback: counts.timeout disagreeing with mutants[] fails closed with exit 4.
  jq '.mutants = (.mutants | map(select(.outcome != "timeout")))' "$dir/buf.json" >"$dir/mismatch-buf.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$triage" --as-of 2026-12-10 \
    "$dir/mismatch-buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 4 ]

  # Dirty source shard cannot reuse committed timeout triage or emit ready_for_review.
  jq '.source_dirty = true' "$dir/buf.json" >"$dir/dirty-buf.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --triage "$triage" --as-of 2026-12-10 \
    "$dir/dirty-buf.json" "$dir/pub.json" "$dir/set.json" "$dir/plan.json" "$dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '
    .source_dirty == true and
    .promotion.status == "inconclusive" and
    .promotion.unclassified_timeout_count == 1 and
    (.promotion.reasons | index("dirty_source_tree") != null) and
    (.promotion.reasons | index("unclassified_timeouts_present") != null)
  ' "$agg_out"

  # Unknown source revision forces inconclusive even with zero timeouts.
  local unk_dir="$mut_root/shards-unknown-rev"
  mkdir -p "$unk_dir"
  write_shard_obs "$unk_dir/buf.json" buf 10 0 0 0 unknown
  write_shard_obs "$unk_dir/pub.json" publication 10 0 0 0 unknown
  write_shard_obs "$unk_dir/set.json" set-ops 10 0 0 0 unknown
  write_shard_obs "$unk_dir/plan.json" plan 10 0 0 0 unknown
  write_shard_obs "$unk_dir/pol.json" integer-policy 10 0 0 0 unknown
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_out" --as-of 2026-12-10 \
    "$unk_dir/buf.json" "$unk_dir/pub.json" "$unk_dir/set.json" "$unk_dir/plan.json" "$unk_dir/pol.json"
  [ "$status" -eq 0 ]
  jq -e '
    .promotion.status == "inconclusive" and
    (.promotion.reasons | index("unknown_source_revision") != null)
  ' "$agg_out"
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
      "source_revision": "deadbeef",
      "mutant_id": "plan:1",
      "source_anchor": "crates/frost-core/src/plan.rs:10:1:plan:true",
      "disposition": "equivalent-mutant",
      "scope": "crates/frost-core/src/plan.rs",
      "rationale": "Identical branch outcome.",
      "owner": "frost-maintainers",
      "tracker": "frost-wou.8",
      "recheck_trigger": "Re-evaluate if plan.rs branching changes.",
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

  # W1-M27: Missing recheck_trigger on waiver fails with exit 2.
  local no_trigger="$mut_root/no-trigger.json"
  jq '.triaged_survivors[0].expiry_date = "2027-01-09" | del(.triaged_survivors[0].recheck_trigger)' \
    "$bad_waiver" >"$no_trigger"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$no_trigger"
  [ "$status" -eq 2 ]
  [[ "$output" == *'missing recheck_trigger'* ]]

  # W1-M27: Invalid calendar dates on review_date, expiry_date, and --as-of fail with exit 2.
  local bad_date="$mut_root/bad-date.json"
  jq '.triaged_survivors[0].review_date = "2026-02-29" | .triaged_survivors[0].expiry_date = "2027-01-09"' \
    "$bad_waiver" >"$bad_date"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$bad_date"
  [ "$status" -eq 2 ]

  jq '.triaged_survivors[0].review_date = "2026-12-09" | .triaged_survivors[0].expiry_date = "2026-04-31"' \
    "$bad_waiver" >"$bad_date"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$bad_date"
  [ "$status" -eq 2 ]

  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-02-30 "$mut_root/verification/mutation/survivor-triage.json"
  [ "$status" -eq 2 ]

  # W1-H5: timeout-slow-test on Build phase fails with exit 2.
  local bad_phase="$mut_root/bad-phase.json"
  cat >"$bad_phase" <<'JSON'
{
  "schema": "frost-mutation-triage/v2",
  "triaged_survivors": [],
  "triaged_timeouts": [
    {
      "source_revision": "deadbeef",
      "mutant_id": "buf:timeout:0",
      "source_anchor": "crates/frost-buf/src/lib.rs:10:1:op:timeout:0",
      "phase": "Build",
      "disposition": "timeout-slow-test",
      "scope": "crates/frost-buf/src/buf.rs",
      "rationale": "Attempted waiver of build timeout.",
      "owner": "frost-maintainers",
      "tracker": "frost-wou.8",
      "recheck_trigger": "Next build.",
      "review_date": "2026-12-09",
      "expiry_date": "2027-03-09"
    }
  ]
}
JSON
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    check-triage --as-of 2026-12-09 "$bad_phase"
  [ "$status" -eq 2 ]
  [[ "$output" == *'must have phase == Test'* ]]
}

@test "mutation-baseline treats failing git status as dirty and never reuses triage" {
  local outcomes_timeout
  outcomes_timeout=$(
    cat <<'JSON'
{
  "outcomes": [
    {
      "scenario": "Baseline",
      "summary": "Success",
      "phase_results": [
        {"phase": "Build", "duration": 10.0, "process_status": "Success"},
        {"phase": "Test", "duration": 5.0, "process_status": "Success"}
      ]
    },
    {
      "scenario": {"Mutant": {"file": "crates/frost-buf/src/buf.rs", "span": {"start": {"line": 80, "column": 5}}, "function": {"function_name": "pop"}, "replacement": "None"}},
      "summary": "Timeout",
      "phase_results": [{"phase": "Test", "duration": 30.0, "process_status": "Timeout"}]
    }
  ]
}
JSON
  )
  local git_fail="$mut_bin/git-status-fail"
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
  local git_clean="$mut_bin/git-status-clean"
  cat >"$git_clean" <<'STUB'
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
    exit 0
    ;;
  *)
    exit 1
    ;;
esac
STUB
  chmod +x "$git_fail" "$git_clean"

  STUB_OUTCOMES_JSON="$outcomes_timeout" STUB_MUTANTS_EXIT=3 \
    GIT="$git_fail" FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out-git-fail"
  [ "$status" -eq 0 ]
  jq -e '
    .source_revision == "98f50c19f8437b49f0cf99c85bf179b953a0509b" and
    .source_dirty == true
  ' "$mut_root/out-git-fail/buf/shard-observation.json"

  # End-to-end check: a shard from failed git status cannot reuse committed timeout triage,
  # while an identical shard from clean git status (exit 0, empty stdout) CAN advance.
  local rev="98f50c19f8437b49f0cf99c85bf179b953a0509b"
  local anchor mid lock_sha cfg_sha
  anchor=$(jq -r '.mutants[0].source_anchor' "$mut_root/out-git-fail/buf/shard-observation.json")
  mid=$(jq -r '.mutants[0].mutant_id' "$mut_root/out-git-fail/buf/shard-observation.json")
  lock_sha=$(jq -r '.lockfile_sha256' "$mut_root/out-git-fail/buf/shard-observation.json")
  cfg_sha=$(jq -r '.config_sha256' "$mut_root/out-git-fail/buf/shard-observation.json")
  local other_dir="$mut_root/other-clean-shards"
  mkdir -p "$other_dir"
  local s
  for s in publication set-ops plan integer-policy; do
    write_shard_obs "$other_dir/$s.raw.json" "$s" 10 0 0 0 "$rev"
    jq --arg l "$lock_sha" --arg c "$cfg_sha" '.lockfile_sha256 = $l | .config_sha256 = $c' \
      "$other_dir/$s.raw.json" >"$other_dir/$s.json"
  done
  local triage="$other_dir/triage.json"
  jq -n --arg rev "$rev" --arg mid "$mid" --arg anchor "$anchor" '{
    schema: "frost-mutation-triage/v2",
    triaged_survivors: [],
    triaged_timeouts: [{
      source_revision: $rev,
      mutant_id: $mid,
      source_anchor: $anchor,
      phase: "Test",
      disposition: "timeout-slow-test",
      scope: "crates/frost-buf/src/buf.rs::pop",
      rationale: "Verified slow test timeout.",
      evidence: "Reproduced at 30s limit.",
      owner: "frost-maintainers",
      tracker: "frost-wou.8",
      review_date: "2026-12-09",
      expiry_date: "2027-03-09",
      recheck_trigger: "Re-check on next buf change.",
      status: "waived"
    }]
  }' >"$triage"

  local agg_fail="$other_dir/agg-fail.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_fail" --triage "$triage" --as-of 2026-12-10 \
    "$mut_root/out-git-fail/buf/shard-observation.json" \
    "$other_dir/publication.json" "$other_dir/set-ops.json" "$other_dir/plan.json" "$other_dir/integer-policy.json"
  [ "$status" -eq 0 ]
  jq -e '
    .source_dirty == true and
    .promotion.status == "inconclusive" and
    .promotion.unclassified_timeout_count == 1 and
    (.promotion.reasons | index("dirty_source_tree") != null)
  ' "$agg_fail"

  STUB_OUTCOMES_JSON="$outcomes_timeout" STUB_MUTANTS_EXIT=3 \
    GIT="$git_clean" FROST_REPO_ROOT="$mut_root" \
    run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    run-shard buf --output-dir "$mut_root/out-git-clean"
  [ "$status" -eq 0 ]
  jq -e '
    .source_revision == "98f50c19f8437b49f0cf99c85bf179b953a0509b" and
    .source_dirty == false
  ' "$mut_root/out-git-clean/buf/shard-observation.json"

  local agg_clean="$other_dir/agg-clean.json"
  FROST_REPO_ROOT="$mut_root" run "$frost_bash" "$mut_root/scripts/mutation-baseline.sh" \
    aggregate --output "$agg_clean" --triage "$triage" --as-of 2026-12-10 \
    "$mut_root/out-git-clean/buf/shard-observation.json" \
    "$other_dir/publication.json" "$other_dir/set-ops.json" "$other_dir/plan.json" "$other_dir/integer-policy.json"
  [ "$status" -eq 0 ]
  jq -e '
    .source_dirty == false and
    .promotion.status == "ready_for_review" and
    .promotion.unclassified_timeout_count == 0
  ' "$agg_clean"
}
