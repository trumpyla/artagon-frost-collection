#!/usr/bin/env bash
# Deterministic priority mutation shard runner, aggregator, and triage checker
# for frost-wou.8. Targets Bash 3.2+ and requires jq (zero Python).
set -euo pipefail
export LC_ALL=C

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
shards_file=${FROST_MUTATION_SHARDS:-"$root/verification/mutation/priority-shards.json"}
mutants_config=${MUTANTS_CONFIG:-"$root/.config/mutants.toml"}
cargo_bin=${CARGO:-cargo}
rustc_bin=${RUSTC:-rustc}
jq_bin=${JQ:-jq}
git_bin=${GIT:-git}

usage() {
  cat >&2 <<'EOF'
Usage:
  scripts/mutation-baseline.sh list-shards
  scripts/mutation-baseline.sh run-shard <shard> [--output-dir <dir>]
  scripts/mutation-baseline.sh normalize-shard --shard <shard> --outcomes <path> --raw-exit <int> --output <path> [--argv-json <json>]
  scripts/mutation-baseline.sh aggregate --output <path> [--triage <triage.json>] [--as-of <YYYY-MM-DD>] <shard-obs.json>...
  scripts/mutation-baseline.sh check-triage [--as-of <YYYY-MM-DD>] <triage.json>
EOF
}

require_tool() {
  local tool=$1
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'error: required tool not found: %s\n' "$tool" >&2
    exit 2
  fi
}

sha256_file() {
  local path=$1
  local out=""
  if command -v sha256sum >/dev/null 2>&1; then
    out=$(sha256sum "$path")
    printf '%s\n' "${out%% *}"
  elif command -v shasum >/dev/null 2>&1; then
    out=$(shasum -a 256 "$path")
    printf '%s\n' "${out%% *}"
  else
    printf 'error: neither sha256sum nor shasum is available\n' >&2
    exit 2
  fi
}

json_array_from_args() {
  if (($# == 0)); then
    printf '[]\n'
  else
    printf '%s\n' "$@" | "$jq_bin" -R . | "$jq_bin" -s .
  fi
}

collect_meta() {
  observed_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  local git_status_out=""
  if source_revision=$("$git_bin" -C "$root" rev-parse HEAD 2>/dev/null) && [[ -n $source_revision ]]; then
    if git_status_out=$("$git_bin" -C "$root" status --porcelain 2>/dev/null); then
      if [[ -n $git_status_out ]]; then
        source_dirty=true
      else
        source_dirty=false
      fi
    else
      source_dirty=true
    fi
  else
    source_revision="unknown"
    source_dirty=true
  fi
  rustc_verbose=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\nrelease: unknown\n')
  host_target=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p')
  [[ -n $host_target ]] || host_target="unknown"
  rustc_version=$(printf '%s\n' "$rustc_verbose" | sed -n '1p')
  [[ -n $rustc_version ]] || rustc_version="rustc unknown"
  cargo_version=$("$cargo_bin" --version 2>/dev/null | sed -n '1p' || printf 'cargo unknown')
  mutants_version=$("$cargo_bin" mutants --version 2>/dev/null | sed -n '1p' || printf 'cargo-mutants unknown')
  if [[ -f "$root/Cargo.lock" ]]; then
    lockfile_sha256=$(sha256_file "$root/Cargo.lock")
  else
    lockfile_sha256="missing"
  fi
  if [[ -f $mutants_config ]]; then
    config_sha256=$(sha256_file "$mutants_config")
  else
    config_sha256="missing"
  fi
}

lookup_shard() {
  local shard_id=$1
  if [[ ! -f $shards_file ]]; then
    printf 'error: priority shards file not found: %s\n' "$shards_file" >&2
    exit 2
  fi
  # shellcheck disable=SC2016
  "$jq_bin" -er --arg id "$shard_id" '.shards[] | select(.id == $id)' "$shards_file" 2>/dev/null
}

cmd_list_shards() {
  require_tool "$jq_bin"
  if [[ ! -f $shards_file ]]; then
    printf 'error: priority shards file not found: %s\n' "$shards_file" >&2
    exit 2
  fi
  "$jq_bin" -er '.shards[].id' "$shards_file"
}

cmd_normalize_shard() {
  require_tool "$jq_bin"
  local shard_id="" outcomes_path="" raw_exit="" out_path="" argv_json="[]"
  while (($# > 0)); do
    case $1 in
      --shard)
        (($# >= 2)) || {
          printf 'error: --shard requires a value\n' >&2
          exit 2
        }
        shard_id=$2
        shift 2
        ;;
      --outcomes)
        (($# >= 2)) || {
          printf 'error: --outcomes requires a value\n' >&2
          exit 2
        }
        outcomes_path=$2
        shift 2
        ;;
      --raw-exit)
        (($# >= 2)) || {
          printf 'error: --raw-exit requires a value\n' >&2
          exit 2
        }
        raw_exit=$2
        shift 2
        ;;
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --argv-json)
        (($# >= 2)) || {
          printf 'error: --argv-json requires a value\n' >&2
          exit 2
        }
        argv_json=$2
        shift 2
        ;;
      *)
        printf 'error: unknown normalize-shard option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ -z $shard_id || -z $outcomes_path || -z $raw_exit || -z $out_path ]]; then
    printf 'error: normalize-shard requires --shard, --outcomes, --raw-exit, and --output\n' >&2
    exit 2
  fi
  if [[ ! $raw_exit =~ ^[0-9]+$ ]]; then
    printf 'error: --raw-exit must be a non-negative integer\n' >&2
    exit 2
  fi

  local shard_json=""
  if ! shard_json=$(lookup_shard "$shard_id"); then
    printf 'error: unknown mutation shard: %s\n' "$shard_id" >&2
    exit 2
  fi

  collect_meta
  local shard_file="" shard_pkg=""
  shard_file=$(printf '%s\n' "$shard_json" | "$jq_bin" -r '.file')
  shard_pkg=$(printf '%s\n' "$shard_json" | "$jq_bin" -r '.package')

  local raw_sha_json="null"
  if [[ -f $outcomes_path ]]; then
    local sha=""
    sha=$(sha256_file "$outcomes_path")
    raw_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  fi

  mkdir -p "$(dirname "$out_path")"

  # Exit codes 0 (all caught), 2 (missed survivors), and 3 (timeouts) are valid
  # measurement outcomes ONLY if outcomes.json parses cleanly with a passing baseline.
  if ((raw_exit != 0 && raw_exit != 2 && raw_exit != 3)); then
    # shellcheck disable=SC2016
    "$jq_bin" -n \
      --arg schema "frost-mutation-shard/v1" \
      --arg shard "$shard_id" \
      --arg pkg "$shard_pkg" \
      --arg file "$shard_file" \
      --arg rev "$source_revision" \
      --argjson dirty "$source_dirty" \
      --arg observed_at "$observed_at" \
      --arg target "$host_target" \
      --arg rustc_ver "$rustc_version" \
      --arg cargo_ver "$cargo_version" \
      --arg mutants_ver "$mutants_version" \
      --arg lock_sha "$lockfile_sha256" \
      --arg cfg_sha "$config_sha256" \
      --argjson argv "$argv_json" \
      --argjson raw_exit "$raw_exit" \
      --arg outcomes_path "$outcomes_path" \
      --argjson raw_sha "$raw_sha_json" \
      '{
        schema: $schema,
        shard: $shard,
        package: $pkg,
        selected_files: [$file],
        status: "invalid",
        reason: "tool_infrastructure_failure",
        source_revision: $rev,
        source_dirty: $dirty,
        observed_at: $observed_at,
        target: $target,
        rustc_version: $rustc_ver,
        cargo_version: $cargo_ver,
        cargo_mutants_version: $mutants_ver,
        lockfile_sha256: $lock_sha,
        config_sha256: $cfg_sha,
        test_env: {
          RUST_TEST_THREADS: "1",
          PROPTEST_RNG_SEED: "279",
          RUSTC_WRAPPER: "",
          RUSTC_WORKSPACE_WRAPPER: "",
          KACHE_DISABLED: "1"
        },
        argv: $argv,
        timeout_policy: "max(30s, ceil(3 * baseline_test_time))",
        baseline: {status: "unknown", duration_secs: null, test_duration_secs: null, total_duration_secs: null, effective_timeout_secs: null},
        raw_exit_code: $raw_exit,
        raw_outcomes: {path: $outcomes_path, sha256: $raw_sha},
        counts: {caught: 0, missed: 0, timeout: 0, unviable: 0, total_mutants: 0},
        mutants: []
      }' >"$out_path"
    printf 'error: shard %s invalidated by infrastructure/usage exit code %s\n' "$shard_id" "$raw_exit" >&2
    return 4
  fi

  if [[ ! -f $outcomes_path ]]; then
    printf 'error: outcomes.json missing for shard %s: %s\n' "$shard_id" "$outcomes_path" >&2
    return 4
  fi

  local parsed=""
  # shellcheck disable=SC2016
  if ! parsed=$("$jq_bin" -e \
    --arg shard "$shard_id" \
    --arg default_file "$shard_file" '
    def is_baseline:
      (.scenario == "Baseline") or ((.scenario | type) == "object" and (.scenario | has("Baseline")));
    def is_mutant:
      ((.scenario | type) == "object" and (.scenario | has("Mutant")));
    def norm_outcome($s):
      if $s == "CaughtMutant" then "caught"
      elif $s == "MissedMutant" then "missed"
      elif $s == "Timeout" then "timeout"
      elif $s == "Unviable" then "unviable"
      else error("unsupported mutant outcome summary: " + ($s | tostring)) end;
    def total_secs($phases):
      if ($phases | type) == "array" then
        ([$phases[] | (.duration // 0)] | add // 0)
      else 0 end;
    def test_phase_secs($phases):
      if ($phases | type) == "array" then
        ([$phases[] | select(.phase == "Test")]) as $tests |
        if ($tests | length) > 0 then
          ([$tests[] | (.duration // 0)] | add // 0)
        else null end
      else null end;
    if ((.outcomes | type) != "array") then
      error("missing .outcomes array in outcomes.json")
    else
      ([.outcomes[] | select(is_baseline)]) as $baselines |
      if ($baselines | length) != 1 then
        error("expected exactly one Baseline outcome, got " + ($baselines | length | tostring))
      else
        ($baselines[0]) as $base |
        ($base.summary == "Success") as $base_ok |
        (total_secs($base.phase_results)) as $base_total_secs |
        (test_phase_secs($base.phase_results)) as $base_test_secs |
        if ($base_ok and ($base_test_secs == null)) then
          error("passing Baseline outcome is missing a Test phase in phase_results")
        else
          (
            if $base_test_secs != null then
              ((($base_test_secs * 3) | ceil) as $scaled | if $scaled > 30 then $scaled else 30 end)
            else null end
          ) as $eff_timeout |
          ([.outcomes[] | select(is_mutant) |
            (.scenario.Mutant) as $m |
            ($m.file // $default_file) as $mfile |
            ($m.span.start.line // $m.line // 0) as $mline |
            ($m.span.start.column // $m.column // 0) as $mcol |
            ($m.span.end.line // null) as $mend_line |
            ($m.span.end.column // null) as $mend_col |
            ($m.function.function_name // $m.symbol // "unknown") as $msym |
            ($m.replacement // "") as $mrep |
            ($m.source_anchor // (
              $mfile + ":" + ($mline | tostring) + ":" + ($mcol | tostring)
              + (if ($mend_line != null and $mend_col != null) then (".." + ($mend_line | tostring) + ":" + ($mend_col | tostring)) else "" end)
              + ":" + $msym + ":" + $mrep
            )) as $manchor |
            ($m.id // ($shard + ":" + $mfile + ":" + ($mline | tostring) + ":" + ($mcol | tostring) + ":" + $msym + ":" + $mrep)) as $mid |
            ((.phase_results // []) | last // {}) as $last_phase |
            {
              mutant_id: $mid,
              source_anchor: $manchor,
              file: $mfile,
              symbol: $msym,
              line: $mline,
              column: $mcol,
              replacement: $mrep,
              outcome: norm_outcome(.summary),
              phase: ($last_phase.phase // null),
              process_status: ($last_phase.process_status // null),
              argv: ((.phase_results // []) | map(.argv // []) | last // [])
            }
          ]) as $mutants |
          ([ $mutants[] | select(.outcome == "caught") ] | length) as $caught |
          ([ $mutants[] | select(.outcome == "missed") ] | length) as $missed |
          ([ $mutants[] | select(.outcome == "timeout") ] | length) as $timeout |
          ([ $mutants[] | select(.outcome == "unviable") ] | length) as $unviable |
          ($mutants | length) as $total |
          (($mutants | map(.mutant_id) | unique | length) == $total) as $ids_unique |
          if ($ids_unique | not) then
            error("duplicate mutant_id detected within shard " + $shard)
          else
            {
              baseline_ok: $base_ok,
              baseline_test_secs: $base_test_secs,
              baseline_total_secs: $base_total_secs,
              effective_timeout_secs: $eff_timeout,
              counts: {
                caught: $caught,
                missed: $missed,
                timeout: $timeout,
                unviable: $unviable,
                total_mutants: $total
              },
              mutants: $mutants
            }
          end
        end
      end
    end
  ' "$outcomes_path"); then
    printf 'error: malformed outcomes.json for shard %s\n' "$shard_id" >&2
    return 2
  fi

  local base_ok=""
  base_ok=$(printf '%s\n' "$parsed" | "$jq_bin" -r '.baseline_ok')
  local status="valid" reason_json="null" rc=0
  if [[ $base_ok != true ]]; then
    status="invalid"
    reason_json='"baseline_failed"'
    rc=4
  fi

  # shellcheck disable=SC2016
  printf '%s\n' "$parsed" | "$jq_bin" \
    --arg schema "frost-mutation-shard/v1" \
    --arg shard "$shard_id" \
    --arg pkg "$shard_pkg" \
    --arg file "$shard_file" \
    --arg status "$status" \
    --argjson reason "$reason_json" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg target "$host_target" \
    --arg rustc_ver "$rustc_version" \
    --arg cargo_ver "$cargo_version" \
    --arg mutants_ver "$mutants_version" \
    --arg lock_sha "$lockfile_sha256" \
    --arg cfg_sha "$config_sha256" \
    --argjson argv "$argv_json" \
    --argjson raw_exit "$raw_exit" \
    --arg outcomes_path "$outcomes_path" \
    --argjson raw_sha "$raw_sha_json" \
    '{
      schema: $schema,
      shard: $shard,
      package: $pkg,
      selected_files: [$file],
      status: $status,
      reason: $reason,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      target: $target,
      rustc_version: $rustc_ver,
      cargo_version: $cargo_ver,
      cargo_mutants_version: $mutants_ver,
      lockfile_sha256: $lock_sha,
      config_sha256: $cfg_sha,
      test_env: {
        RUST_TEST_THREADS: "1",
        PROPTEST_RNG_SEED: "279",
        RUSTC_WRAPPER: "",
        RUSTC_WORKSPACE_WRAPPER: "",
        KACHE_DISABLED: "1"
      },
      argv: $argv,
      timeout_policy: "max(30s, ceil(3 * baseline_test_time))",
      baseline: {
        status: (if .baseline_ok then "passed" else "failed" end),
        duration_secs: .baseline_test_secs,
        test_duration_secs: .baseline_test_secs,
        total_duration_secs: .baseline_total_secs,
        effective_timeout_secs: .effective_timeout_secs
      },
      raw_exit_code: $raw_exit,
      raw_outcomes: {
        path: $outcomes_path,
        sha256: $raw_sha
      },
      counts: .counts,
      mutants: .mutants
    }' >"$out_path"

  if ((rc != 0)); then
    printf 'error: unmutated baseline failed for shard %s; shard marked invalid\n' "$shard_id" >&2
  fi
  return "$rc"
}

cmd_run_shard() {
  require_tool "$jq_bin"
  require_tool "$cargo_bin"
  if (($# < 1)); then
    printf 'error: run-shard requires a shard id\n' >&2
    exit 2
  fi
  local shard_id=$1
  shift
  local out_root=${MUTANTS_OUTPUT_DIR:-"$root/target/mutants"}
  while (($# > 0)); do
    case $1 in
      --output-dir)
        (($# >= 2)) || {
          printf 'error: --output-dir requires a value\n' >&2
          exit 2
        }
        out_root=$2
        shift 2
        ;;
      *)
        printf 'error: unknown run-shard option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  local shard_json=""
  if ! shard_json=$(lookup_shard "$shard_id"); then
    printf 'error: unknown mutation shard: %s\n' "$shard_id" >&2
    exit 2
  fi
  local shard_file=""
  shard_file=$(printf '%s\n' "$shard_json" | "$jq_bin" -r '.file')

  if ! "$cargo_bin" mutants --version >/dev/null 2>&1; then
    printf 'error: cargo-mutants is unavailable on PATH; cannot run shard %s\n' "$shard_id" >&2
    exit 1
  fi

  local shard_out="$out_root/$shard_id"
  mkdir -p "$shard_out"
  local cmd=(
    "$cargo_bin" mutants
    --config "$mutants_config"
    --test-tool cargo
    --test-workspace=true
    --no-shuffle
    --jobs 1
    --jobserver-tasks 2
    --file "$shard_file"
    --output "$shard_out"
  )
  local argv_json=""
  argv_json=$(json_array_from_args "${cmd[@]}")

  local rc=0
  if (
    cd "$root"
    RUST_TEST_THREADS=1 PROPTEST_RNG_SEED=279 \
      RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER="" KACHE_DISABLED=1 \
      "${cmd[@]}"
  ); then
    rc=0
  else
    rc=$?
  fi

  local outcomes_path="$shard_out/outcomes.json"
  if [[ ! -f $outcomes_path && -f "$shard_out/mutants.out/outcomes.json" ]]; then
    outcomes_path="$shard_out/mutants.out/outcomes.json"
  fi

  cmd_normalize_shard \
    --shard "$shard_id" \
    --outcomes "$outcomes_path" \
    --raw-exit "$rc" \
    --output "$shard_out/shard-observation.json" \
    --argv-json "$argv_json"
}

validate_triage_json() {
  local triage_path=$1
  local as_of=$2
  # shellcheck disable=SC2016
  "$jq_bin" -e --arg as_of "$as_of" '
    def is_leap_year($y):
      (($y % 4) == 0) and ((($y % 100) != 0) or (($y % 400) == 0));
    def days_in_month($y; $m):
      if ($m == 1 or $m == 3 or $m == 5 or $m == 7 or $m == 8 or $m == 10 or $m == 12) then 31
      elif ($m == 4 or $m == 6 or $m == 9 or $m == 11) then 30
      elif $m == 2 then (if is_leap_year($y) then 29 else 28 end)
      else 0 end;
    def is_iso_date($d):
      (($d | type) == "string")
      and ($d | test("^[0-9]{4}-[0-9]{2}-[0-9]{2}$"))
      and (
        ($d | split("-") | map(tonumber)) as $p |
        ($p[0] >= 1) and ($p[1] >= 1) and ($p[1] <= 12)
        and ($p[2] >= 1) and ($p[2] <= days_in_month($p[0]; $p[1]))
      );
    def non_empty_str($v):
      (($v | type) == "string") and (($v | length) > 0);
    def valid_phases:
      ["Check", "Build", "Test"];
    def waiver_disps:
      ["equivalent-mutant", "performance-fast-path", "defensive-overflow-guard", "diagnostic-only", "timeout-slow-test"];
    def survivor_disps:
      ["test-gap", "equivalent-mutant", "performance-fast-path", "defensive-overflow-guard", "diagnostic-only"];
    def timeout_disps:
      ["timeout-progress-defect", "timeout-slow-test", "timeout-infrastructure"];
    def validate_entry($e; $kind):
      if ($e | type) != "object" then ["non-object entry in " + $kind]
      elif (non_empty_str($e.mutant_id) | not) then ["missing mutant_id in " + $kind]
      elif (non_empty_str($e.source_revision) | not) then ["missing source_revision for " + $e.mutant_id + " in " + $kind]
      elif (non_empty_str($e.source_anchor) | not) then ["missing source_anchor for " + $e.mutant_id + " in " + $kind]
      elif ($kind == "triaged_survivors") and ((survivor_disps | index($e.disposition)) == null) then
        ["invalid survivor disposition " + ($e.disposition | tostring) + " for " + $e.mutant_id]
      elif ($kind == "triaged_timeouts") and ((timeout_disps | index($e.disposition)) == null) then
        ["invalid timeout disposition " + ($e.disposition | tostring) + " for " + $e.mutant_id]
      else
        (
          (if $kind == "triaged_timeouts" then
             [
               (if ((valid_phases | index($e.phase)) == null) then
                  "timeout entry " + $e.mutant_id + " missing valid phase (Check|Build|Test)"
                else empty end),
               (if ($e.disposition == "timeout-slow-test" and $e.phase != "Test") then
                  "timeout-slow-test entry " + $e.mutant_id + " must have phase == Test"
                else empty end),
               (if ($e.disposition == "timeout-progress-defect" and $e.status == "resolved") then
                  (if (($e.obligation_ids | type) != "array" or ($e.obligation_ids | length) == 0) then
                     "resolved timeout-progress-defect " + $e.mutant_id + " missing obligation_ids"
                   else empty end),
                  (if (non_empty_str($e.evidence) | not) then
                     "resolved timeout-progress-defect " + $e.mutant_id + " missing evidence"
                   else empty end)
                else empty end)
             ]
           else [] end)
          +
          (if (waiver_disps | index($e.disposition)) != null then
             [
               (if (non_empty_str($e.scope) | not) then "waiver " + $e.mutant_id + " missing scope" else empty end),
               (if (non_empty_str($e.rationale) | not) then "waiver " + $e.mutant_id + " missing rationale" else empty end),
               (if (non_empty_str($e.owner) | not) then "waiver " + $e.mutant_id + " missing owner" else empty end),
               (if (non_empty_str($e.tracker) | not) then "waiver " + $e.mutant_id + " missing tracker" else empty end),
               (if (non_empty_str($e.recheck_trigger) | not) then "waiver " + $e.mutant_id + " missing recheck_trigger" else empty end),
               (if (is_iso_date($e.review_date) | not) then "waiver " + $e.mutant_id + " missing valid calendar YYYY-MM-DD review_date" else empty end),
               (if (is_iso_date($e.expiry_date) | not) then "waiver " + $e.mutant_id + " missing valid calendar YYYY-MM-DD expiry_date" else empty end),
               (if (is_iso_date($e.review_date) and is_iso_date($e.expiry_date) and ($e.expiry_date < $e.review_date)) then "waiver " + $e.mutant_id + " expiry_date precedes review_date" else empty end)
             ]
           elif $e.disposition == "test-gap" and ($e.status == "resolved") then
             [
               (if (($e.obligation_ids | type) != "array" or ($e.obligation_ids | length) == 0) then "resolved test-gap " + $e.mutant_id + " missing obligation_ids" else empty end),
               (if (non_empty_str($e.evidence) | not) then "resolved test-gap " + $e.mutant_id + " missing kill evidence" else empty end)
             ]
           else [] end)
        )
      end;
    if (is_iso_date($as_of) | not) then
      error("invalid --as-of calendar date: " + $as_of)
    elif .schema != "frost-mutation-triage/v2" then
      error("expected schema frost-mutation-triage/v2")
    elif ((.triaged_survivors | type) != "array") or ((.triaged_timeouts | type) != "array") then
      error("triaged_survivors and triaged_timeouts must be arrays")
    else
      ((.triaged_survivors | map(validate_entry(.; "triaged_survivors")) | flatten)
       + (.triaged_timeouts | map(validate_entry(.; "triaged_timeouts")) | flatten)
       + (if ((.triaged_timeouts | map([.source_revision, .mutant_id, .source_anchor]) | unique | length) != (.triaged_timeouts | length)) then
            ["duplicate (source_revision, mutant_id, source_anchor) in triaged_timeouts"]
          else [] end)
       + (if ((.triaged_survivors | map([.source_revision, .mutant_id, .source_anchor]) | unique | length) != (.triaged_survivors | length)) then
            ["duplicate (source_revision, mutant_id, source_anchor) in triaged_survivors"]
          else [] end)
      ) as $errs |
      if ($errs | length) > 0 then
        error($errs | join("; "))
      else
        ((.triaged_survivors + .triaged_timeouts)
          | map(select(. as $item | (waiver_disps | index($item.disposition)) != null))) as $waivers |
        ([ $waivers[] | select(.expiry_date < $as_of) | .mutant_id ]) as $expired |
        ([ $waivers[] | select(.expiry_date >= $as_of) | .mutant_id ]) as $active |
        ([ .triaged_timeouts[] | select(.disposition == "timeout-progress-defect" and .status != "resolved") | .mutant_id ]) as $open_progress |
        ([ .triaged_timeouts[] | select(.disposition == "timeout-infrastructure") | .mutant_id ]) as $infra_timeouts |
        ([ .triaged_timeouts[] | select((.disposition == "timeout-slow-test") or (.disposition == "timeout-progress-defect" and .status == "resolved")) | .mutant_id ]) as $classified_timeouts |
        {
          valid: true,
          as_of: $as_of,
          active_waivers: $active,
          expired_waivers: $expired,
          open_progress_defects: $open_progress,
          infrastructure_timeouts: $infra_timeouts,
          classified_timeouts: $classified_timeouts,
          waivers: ($waivers | map({
            source_revision: .source_revision,
            mutant_id: .mutant_id,
            source_anchor: .source_anchor,
            disposition: .disposition,
            expiry_date: .expiry_date
          })),
          timeout_entries: (.triaged_timeouts | map({
            source_revision: .source_revision,
            mutant_id: .mutant_id,
            source_anchor: .source_anchor,
            phase: .phase,
            disposition: .disposition,
            status: (.status // ""),
            expiry_date: (.expiry_date // null)
          }))
        }
      end
    end
  ' "$triage_path"
}

cmd_check_triage() {
  require_tool "$jq_bin"
  local as_of="" triage_path=""
  as_of=$(date -u '+%Y-%m-%d')
  while (($# > 0)); do
    case $1 in
      --as-of)
        (($# >= 2)) || {
          printf 'error: --as-of requires YYYY-MM-DD\n' >&2
          exit 2
        }
        as_of=$2
        shift 2
        ;;
      -*)
        printf 'error: unknown check-triage option: %s\n' "$1" >&2
        exit 2
        ;;
      *)
        if [[ -n $triage_path ]]; then
          printf 'error: unexpected extra argument: %s\n' "$1" >&2
          exit 2
        fi
        triage_path=$1
        shift
        ;;
    esac
  done
  if [[ -z $triage_path || ! -f $triage_path ]]; then
    printf 'error: triage file missing: %s\n' "$triage_path" >&2
    exit 2
  fi
  if [[ ! $as_of =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    printf 'error: --as-of must be YYYY-MM-DD\n' >&2
    exit 2
  fi

  local summary=""
  if ! summary=$(validate_triage_json "$triage_path" "$as_of"); then
    exit 2
  fi
  printf '%s\n' "$summary"
  local expired_count=0
  expired_count=$(printf '%s\n' "$summary" | "$jq_bin" -r '.expired_waivers | length')
  if ((expired_count > 0)); then
    printf 'error: %s expired mutation waiver(s) detected as of %s\n' "$expired_count" "$as_of" >&2
    return 3
  fi
  return 0
}

cmd_aggregate() {
  require_tool "$jq_bin"
  local out_path="" triage_path="" as_of=""
  as_of=$(date -u '+%Y-%m-%d')
  local inputs=()
  while (($# > 0)); do
    case $1 in
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --triage)
        (($# >= 2)) || {
          printf 'error: --triage requires a value\n' >&2
          exit 2
        }
        triage_path=$2
        shift 2
        ;;
      --as-of)
        (($# >= 2)) || {
          printf 'error: --as-of requires YYYY-MM-DD\n' >&2
          exit 2
        }
        as_of=$2
        shift 2
        ;;
      -*)
        printf 'error: unknown aggregate option: %s\n' "$1" >&2
        exit 2
        ;;
      *)
        inputs+=("$1")
        shift
        ;;
    esac
  done

  if [[ -z $out_path ]]; then
    printf 'error: aggregate requires --output <path>\n' >&2
    exit 2
  fi
  if ((${#inputs[@]} == 0)); then
    printf 'error: aggregate requires one or more shard observation files\n' >&2
    exit 2
  fi
  if [[ ! -f $shards_file ]]; then
    printf 'error: priority shards file not found: %s\n' "$shards_file" >&2
    exit 2
  fi

  local triage_summary='{"valid":true,"as_of":"","active_waivers":[],"expired_waivers":[],"open_progress_defects":[],"infrastructure_timeouts":[],"classified_timeouts":[],"waivers":[],"timeout_entries":[]}'
  if [[ -n $triage_path ]]; then
    if [[ ! -f $triage_path ]]; then
      printf 'error: triage file not found: %s\n' "$triage_path" >&2
      exit 2
    fi
    if ! triage_summary=$(validate_triage_json "$triage_path" "$as_of"); then
      exit 2
    fi
  else
    # Still validate --as-of calendar date even without --triage.
    # shellcheck disable=SC2016
    if ! "$jq_bin" -n -e --arg as_of "$as_of" '
      def is_leap_year($y): (($y % 4) == 0) and ((($y % 100) != 0) or (($y % 400) == 0));
      def days_in_month($y; $m):
        if ($m == 1 or $m == 3 or $m == 5 or $m == 7 or $m == 8 or $m == 10 or $m == 12) then 31
        elif ($m == 4 or $m == 6 or $m == 9 or $m == 11) then 30
        elif $m == 2 then (if is_leap_year($y) then 29 else 28 end)
        else 0 end;
      ($as_of | test("^[0-9]{4}-[0-9]{2}-[0-9]{2}$"))
      and (($as_of | split("-") | map(tonumber)) as $p |
           ($p[0] >= 1) and ($p[1] >= 1) and ($p[1] <= 12)
           and ($p[2] >= 1) and ($p[2] <= days_in_month($p[0]; $p[1])))
    ' >/dev/null; then
      printf 'error: invalid --as-of calendar date: %s\n' "$as_of" >&2
      exit 2
    fi
  fi

  local f=""
  for f in "${inputs[@]}"; do
    if [[ ! -f $f ]]; then
      printf 'error: shard observation file not found: %s\n' "$f" >&2
      exit 2
    fi
  done

  local expected_shards_json=""
  expected_shards_json=$("$jq_bin" -c '[.shards[].id] | sort' "$shards_file")
  local now_utc=""
  now_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')

  local agg=""
  # shellcheck disable=SC2016
  if ! agg=$("$jq_bin" -s -e \
    --argjson expected_shards "$expected_shards_json" \
    --argjson triage "$triage_summary" \
    --arg as_of "$as_of" \
    --arg now_utc "$now_utc" '
    def is_nonneg_int($v):
      (($v | type) == "number") and (($v | floor) == $v) and ($v >= 0);
    def non_empty_str($v):
      (($v | type) == "string") and (($v | length) > 0);
    def valid_phases:
      ["Check", "Build", "Test"];
    def valid_counts($c):
      (($c | type) == "object")
      and is_nonneg_int($c.caught)
      and is_nonneg_int($c.missed)
      and is_nonneg_int($c.timeout)
      and is_nonneg_int($c.unviable)
      and is_nonneg_int($c.total_mutants)
      and (($c.caught + $c.missed + $c.timeout + $c.unviable) == $c.total_mutants);
    def mutants_match_counts($s):
      (($s.mutants | type) == "array")
      and (($s.mutants | length) == $s.counts.total_mutants)
      and (([ $s.mutants[] | select(.outcome == "caught") ] | length) == $s.counts.caught)
      and (([ $s.mutants[] | select(.outcome == "missed") ] | length) == $s.counts.missed)
      and (([ $s.mutants[] | select(.outcome == "timeout") ] | length) == $s.counts.timeout)
      and (([ $s.mutants[] | select(.outcome == "unviable") ] | length) == $s.counts.unviable);
    def valid_timeout_row($m):
      non_empty_str($m.mutant_id)
      and non_empty_str($m.source_anchor)
      and ((valid_phases | index($m.phase)) != null)
      and ($m.process_status == "Timeout");
    if any(.[]; .schema != "frost-mutation-shard/v1") then
      error("all inputs must use schema frost-mutation-shard/v1")
    elif any(.[]; (valid_counts(.counts) | not)) then
      error("malformed or inconsistent raw counts in shard observation")
    elif any(.[]; (mutants_match_counts(.) | not)) then
      error("shard mutant outcome rows disagree with recorded counts")
    elif any(.[]; .status != "valid" or .baseline.status != "passed") then
      error("one or more shards have invalid status or failed baseline")
    else
      ([ .[].shard ]) as $seen_shards |
      if ($seen_shards | length) != ($seen_shards | unique | length) then
        error("duplicate shard observation detected")
      elif ($seen_shards | sort) != $expected_shards then
        error("incomplete or unexpected shard set: got " + (($seen_shards | sort) | join(",")))
      elif (([ .[].source_revision ] | unique | length) != 1)
        or (([ .[].target ] | unique | length) != 1)
        or (([ .[].lockfile_sha256 ] | unique | length) != 1)
        or (([ .[].config_sha256 ] | unique | length) != 1) then
        error("shard observations disagree on source_revision, target, lockfile_sha256, or config_sha256")
      else
        ([ .[].mutants[] ]) as $all_mutants |
        if ($all_mutants | map(.mutant_id) | unique | length) != ($all_mutants | length) then
          error("duplicate mutant_id across shards")
        elif any($all_mutants[] | select(.outcome == "timeout"); (valid_timeout_row(.) | not)) then
          error("timeout mutant row missing valid mutant_id, source_anchor, phase, or process_status == Timeout")
        else
          (.[0].source_revision) as $run_rev |
          (any(.[]; .source_dirty != false)) as $any_dirty |
          ((($run_rev | type) != "string") or (($run_rev | length) == 0) or ($run_rev == "unknown")) as $unknown_rev |
          ($any_dirty or $unknown_rev) as $unclean_source |
          ([ .[].counts.caught ] | add // 0) as $caught |
          ([ .[].counts.missed ] | add // 0) as $missed |
          ([ .[].counts.timeout ] | add // 0) as $timeout |
          ([ .[].counts.unviable ] | add // 0) as $unviable |
          ([ .[].counts.total_mutants ] | add // 0) as $total |
          ($caught + $missed) as $denom |
          ([ $all_mutants[] | select(.outcome == "timeout") ]) as $current_timeouts |
          if ($current_timeouts | length) != $timeout then
            error("current timeout mutant count disagrees with aggregate timeout count")
          else
            ($triage.timeout_entries // []) as $t_entries |
            ([ $current_timeouts[] as $t |
               (if $unclean_source then [] else
                 [ $t_entries[]
                    | select(
                        .source_revision == $run_rev
                        and .mutant_id == $t.mutant_id
                        and .source_anchor == $t.source_anchor
                        and .phase == $t.phase
                      )
                 ]
               end) as $matches |
               if ($matches | length) == 0 then
                 {mutant_id: $t.mutant_id, kind: "unclassified"}
               else
                 ($matches[0]) as $m |
                 if $m.disposition == "timeout-infrastructure" then
                   {mutant_id: $t.mutant_id, kind: "infrastructure"}
                 elif $m.disposition == "timeout-progress-defect" and $m.status != "resolved" then
                   {mutant_id: $t.mutant_id, kind: "open_progress"}
                 elif ($m.disposition == "timeout-slow-test" and $t.phase == "Test")
                      or ($m.disposition == "timeout-progress-defect" and $m.status == "resolved") then
                   {mutant_id: $t.mutant_id, kind: "classified"}
                 else
                   {mutant_id: $t.mutant_id, kind: "unclassified"}
                 end
               end
            ]) as $timeout_classifications |
            ([ $timeout_classifications[] | select(.kind == "unclassified") ] | length) as $unclassified_timeouts |
            ([ $timeout_classifications[] | select(.kind == "open_progress") ] | length) as $open_progress |
            ([ $timeout_classifications[] | select(.kind == "infrastructure") ] | length) as $infra_timeouts |
            ([ ($triage.waivers // [])[]
               | select(.source_revision == $run_rev and .expiry_date < $as_of)
            ] | length) as $expired_waivers |
            (
              (if $any_dirty then ["dirty_source_tree"] else [] end)
              + (if $unknown_rev then ["unknown_source_revision"] else [] end)
              + (if $unclassified_timeouts > 0 then ["unclassified_timeouts_present"] else [] end)
              + (if $open_progress > 0 then ["unresolved_timeout_progress_defects"] else [] end)
              + (if $infra_timeouts > 0 then ["infrastructure_timeouts_present"] else [] end)
              + (if $denom == 0 then ["zero_score_denominator"] else [] end)
              + (if $expired_waivers > 0 then ["expired_waivers_present"] else [] end)
            ) as $reasons |
            (
              if $infra_timeouts > 0 then "invalid_infrastructure_timeout"
              elif $unclean_source or ($unclassified_timeouts > 0) or ($open_progress > 0) or ($denom == 0) then "inconclusive"
              elif $expired_waivers > 0 then "blocked_expired_waivers"
              else "ready_for_review" end
            ) as $promo_status |
            (.[0]) as $first |
            {
              schema: "frost-mutation-observation/v1",
              observed_at: $now_utc,
              source_revision: $first.source_revision,
              source_dirty: $any_dirty,
              target: $first.target,
              rustc_version: $first.rustc_version,
              cargo_version: $first.cargo_version,
              cargo_mutants_version: $first.cargo_mutants_version,
              lockfile_sha256: $first.lockfile_sha256,
              config_sha256: $first.config_sha256,
              test_env: $first.test_env,
              score_gating_enabled: false,
              counts: {
                caught: $caught,
                missed: $missed,
                timeout: $timeout,
                unviable: $unviable,
                total_mutants: $total
              },
              score: {
                formula: "caught / (caught + missed)",
                numerator: $caught,
                denominator: $denom,
                ratio: (if $denom > 0 then ($caught / $denom) else null end),
                percent: (if $denom > 0 then ($caught * 100 / $denom) else null end)
              },
              promotion: {
                status: $promo_status,
                reasons: $reasons,
                unclassified_timeout_count: $unclassified_timeouts,
                open_progress_defect_count: $open_progress,
                infrastructure_timeout_count: $infra_timeouts,
                expired_waiver_count: $expired_waivers
              },
              shards: (sort_by(.shard) | map({
                shard: .shard,
                package: .package,
                selected_files: .selected_files,
                argv: .argv,
                timeout_policy: .timeout_policy,
                baseline: .baseline,
                raw_exit_code: .raw_exit_code,
                raw_outcomes: .raw_outcomes,
                counts: .counts
              }))
            }
          end
        end
      end
    end
  ' "${inputs[@]}"); then
    exit 4
  fi

  mkdir -p "$(dirname "$out_path")"
  printf '%s\n' "$agg" >"$out_path"
  return 0
}

if (($# < 1)); then
  usage
  exit 2
fi

subcmd=$1
shift
case $subcmd in
  list-shards) cmd_list_shards "$@" ;;
  run-shard) cmd_run_shard "$@" ;;
  normalize-shard) cmd_normalize_shard "$@" ;;
  aggregate) cmd_aggregate "$@" ;;
  check-triage) cmd_check_triage "$@" ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    printf 'error: unknown subcommand: %s\n' "$subcmd" >&2
    usage
    exit 2
    ;;
esac
