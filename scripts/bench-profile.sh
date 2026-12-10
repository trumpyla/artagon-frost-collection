#!/usr/bin/env bash
# Capture the selected release benchmark and its symbols with samply, validate
# profile integrity and sample totals, and emit a sanitized
# frost-bench-profile-observation/v1 receipt while keeping raw profiles private.
set -euo pipefail
export LC_ALL=C

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
cd "$root"

jq_bin=${JQ:-jq}
cargo_bin=${CARGO:-cargo}
rustc_bin=${RUSTC:-rustc}
git_bin=${GIT:-git}
sampler=${SAMPLY:-samply}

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

file_bytes() {
  local path=$1
  if [[ ! -f $path ]]; then
    printf '0\n'
    return 0
  fi
  wc -c <"$path" | tr -d ' '
}

collect_host_meta() {
  observed_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  os_name=$(uname -s 2>/dev/null || printf 'unknown')
  arch_name=$(uname -m 2>/dev/null || printf 'unknown')
  if "$git_bin" rev-parse HEAD >/dev/null 2>&1; then
    source_revision=$("$git_bin" rev-parse HEAD)
    if [[ -n $("$git_bin" status --porcelain 2>/dev/null) ]]; then
      source_dirty=true
    else
      source_dirty=false
    fi
  else
    source_revision="unknown"
    source_dirty=true
  fi
  rustc_verbose=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\n')
  target_triple=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p')
  [[ -n $target_triple ]] || target_triple="unknown"
  rustc_version=$(printf '%s\n' "$rustc_verbose" | sed -n '1p')
  [[ -n $rustc_version ]] || rustc_version="rustc unknown"
  samply_version=$("$sampler" --version 2>/dev/null | sed -n '1p' || printf 'samply unknown')
}

write_observation() {
  local out_path=$1
  local kind=$2
  local status=$3
  local reason_json=$4
  local bench_name=$5
  local symbolic_cmd=$6
  local case_names_json=$7
  local proc_exit=$8
  local thread_count=$9
  local sample_total=${10}
  local archive_bytes=${11}
  local archive_sha_json=${12}
  local perf_smoke_json=${13}
  local effective_mode=${14}

  # Never emit usernames, hostnames, absolute checkout paths, or raw command lines.
  # shellcheck disable=SC2016
  "$jq_bin" -n \
    --arg schema "frost-bench-profile-observation/v1" \
    --arg kind "$kind" \
    --arg status "$status" \
    --argjson reason "$reason_json" \
    --arg effective_mode "$effective_mode" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg target "$target_triple" \
    --arg os "$os_name" \
    --arg arch "$arch_name" \
    --arg rustc_ver "$rustc_version" \
    --arg samply_ver "$samply_version" \
    --arg bench "$bench_name" \
    --arg symbolic_cmd "$symbolic_cmd" \
    --argjson cases "$case_names_json" \
    --argjson exit_code "$proc_exit" \
    --argjson threads "$thread_count" \
    --argjson samples "$sample_total" \
    --argjson bytes "$archive_bytes" \
    --argjson sha "$archive_sha_json" \
    --argjson perf_smoke "$perf_smoke_json" \
    '{
      schema: $schema,
      kind: $kind,
      status: $status,
      reason: $reason,
      effective_mode: $effective_mode,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      target: $target,
      os: $os,
      arch: $arch,
      rustc_version: $rustc_ver,
      samply_version: $samply_ver,
      bench_target: $bench,
      symbolic_command: $symbolic_cmd,
      case_names: $cases,
      process_exit_code: $exit_code,
      thread_count: $threads,
      sample_total: $samples,
      archive_bytes: $bytes,
      archive_sha256: $sha,
      perf_stat_smoke: $perf_smoke,
      raw_profile_policy: "private_scratch_do_not_publish"
    }' >"$out_path"
}

validate_profile_archive() {
  local archive_path=$1
  if [[ ! -s $archive_path ]]; then
    printf 'missing_or_empty_archive\n'
    return 1
  fi
  if ! gzip -t "$archive_path" >/dev/null 2>&1; then
    printf 'invalid_gzip_archive\n'
    return 1
  fi
  local counts=""
  # shellcheck disable=SC2016
  if ! counts=$(gzip -dc "$archive_path" | "$jq_bin" -e '
    if (.threads | type) != "array" then
      error("missing threads array")
    else
      ([ .threads[]
         | ((.samples.length // (if (.samples.time | type) == "array" then (.samples.time | length) else 0 end) // 0))
       ] | add // 0) as $samples |
      {threads: (.threads | length), samples: $samples}
    end
  ' 2>/dev/null); then
    printf 'malformed_profile_json\n'
    return 1
  fi
  local samples=0
  samples=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
  if ((samples <= 0)); then
    printf 'zero_profile_samples\n'
    return 1
  fi
  printf '%s\n' "$counts"
  return 0
}

mode="profile"
if [[ ${1:-} == --smoke ]]; then
  mode="smoke"
  shift
fi
if (($# > 0)); then
  printf 'error: unexpected argument: %s\n' "$1" >&2
  exit 2
fi

if ! command -v "$sampler" >/dev/null 2>&1; then
  echo 'Install samply to capture an optional CPU profile.' >&2
  exit 1
fi
if ! command -v "$jq_bin" >/dev/null 2>&1; then
  echo 'jq is required for bench-profile receipt validation.' >&2
  exit 2
fi

collect_host_meta

if [[ $mode == smoke ]]; then
  mkdir -p target/bench-profiles
  report=$(mktemp -d "target/bench-profiles/smoke.XXXXXXXX")
  perf_smoke_json='"unavailable"'
  if [[ $os_name == Linux ]] && command -v perf >/dev/null 2>&1; then
    if perf stat -e task-clock -- true >/dev/null 2>&1; then
      perf_smoke_json='"passed"'
    else
      perf_smoke_json='"permission_denied_or_failed"'
    fi
  fi
  smoke_target=${SMOKE_CMD:-true}
  smoke_rc=0
  if "$sampler" record --save-only -o "$report/smoke.json.gz" -- "$smoke_target" >"$report/smoke.log" 2>&1; then
    smoke_rc=0
  else
    smoke_rc=$?
  fi
  if ((smoke_rc != 0)); then
    write_observation "$report/observation.json" "permission_smoke" "failed" '"samply_permission_or_exec_failed"' \
      "smoke" "samply record --save-only -- <smoke-workload>" "[]" "$smoke_rc" 0 0 0 "null" "$perf_smoke_json" "smoke"
    printf 'samply smoke failed with exit %s; receipt written to %s/observation.json\n' "$smoke_rc" "$report" >&2
    exit "$smoke_rc"
  fi
  counts=""
  if ! counts=$(validate_profile_archive "$report/smoke.json.gz"); then
    archive_bytes=$(file_bytes "$report/smoke.json.gz")
    archive_sha_json="null"
    if [[ -f "$report/smoke.json.gz" ]]; then
      sha=$(sha256_file "$report/smoke.json.gz")
      archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
    fi
    reason_json=$(printf '%s' "$counts" | "$jq_bin" -R .)
    write_observation "$report/observation.json" "permission_smoke" "invalid" "$reason_json" \
      "smoke" "samply record --save-only -- <smoke-workload>" "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke"
    printf 'samply smoke archive invalid (%s)\n' "$counts" >&2
    exit 1
  fi
  thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
  sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
  archive_bytes=$(file_bytes "$report/smoke.json.gz")
  sha=$(sha256_file "$report/smoke.json.gz")
  archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  write_observation "$report/observation.json" "permission_smoke" "measured" "null" \
    "smoke" "samply record --save-only -- <smoke-workload>" "[]" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke"
  printf 'Smoke receipt written to %s/observation.json\n' "$report"
  exit 0
fi

bench=${BENCH:-ordered_sets}
if [[ ! $bench =~ ^[a-zA-Z0-9_][a-zA-Z0-9_-]*$ ]]; then
  printf 'Invalid Cargo benchmark name: %s\n' "$bench" >&2
  exit 2
fi

mkdir -p target/bench-profiles
report=$(mktemp -d "target/bench-profiles/$bench.XXXXXXXX")
printf 'Recording files in %s\n' "$report"
export CARGO_PROFILE_BENCH_DEBUG=line-tables-only
"$cargo_bin" bench --workspace --locked --all-features --bench "$bench" \
  --no-run --message-format=json-render-diagnostics >"$report/artifacts.jsonl"
# $bench in the expression is jq's bound argument.
# shellcheck disable=SC2016
binary=$("$jq_bin" -ser --arg bench "$bench" '
  [.[] | select(.reason == "compiler-artifact" and .target.name == $bench and
    (.target.kind | index("bench")) and .executable != null) | .executable] | unique |
  if length == 1 then .[0] else error("expected one benchmark executable") end
' "$report/artifacts.jsonl")
unset FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK
effective_mode="full"
symbolic_cmd="make bench-profile BENCH=$bench FROST_KACHE=0"

sampler_rc=0
if "$sampler" record --save-only -o "$report/profile.json.gz" -- "$binary" >"$report/bench.csv"; then
  sampler_rc=0
else
  sampler_rc=$?
fi

if ((sampler_rc != 0)); then
  write_observation "$report/observation.json" "bench_profile" "failed" '"samply_record_failed"' \
    "$bench" "$symbolic_cmd" "[]" "$sampler_rc" 0 0 0 "null" "null" "$effective_mode"
  printf 'samply exited with status %s\n' "$sampler_rc" >&2
  exit "$sampler_rc"
fi

if [[ ! -s $report/bench.csv ]]; then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"empty_bench_csv"' \
    "$bench" "$symbolic_cmd" "[]" 0 0 0 0 "null" "null" "$effective_mode"
  echo 'Benchmark produced empty CSV output.' >&2
  exit 1
fi

csv_check=""
# shellcheck disable=SC2016
if ! csv_check=$("$jq_bin" -Rs '
  (split("\n") | map(gsub("\r$"; "")) | map(select(length > 0))) as $lines |
  if ($lines | length) == 0 then
    {ok: false, reason: "empty_bench_csv", cases: []}
  elif any($lines[]; startswith("#")) then
    {ok: false, reason: "unexpected_comment_or_quick_marker_in_profile_csv", cases: []}
  elif any($lines[]; startswith("case\t")) then
    {ok: false, reason: "inventory_output_in_profile_csv", cases: []}
  else
    ($lines[0]) as $hdr |
    (
      if $hdr == "case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns" then
        12
      elif $hdr == "case,median_ns" then
        2
      else
        0
      end
    ) as $expected_cols |
    if $expected_cols == 0 then
      {ok: false, reason: "missing_or_unrecognized_bench_csv_header", cases: []}
    else
      ($lines[1:] | map(split(","))) as $data |
      if ($data | length) == 0 then
        {ok: false, reason: "zero_timed_csv_rows", cases: []}
      elif any($data[];
        (length != $expected_cols)
        or ((.[0] | length) == 0)
        or (any(.[1:][]; (test("^[0-9]+(\\.[0-9]+)?$") | not)))
      ) then
        {ok: false, reason: "malformed_bench_csv", cases: []}
      else
        {ok: true, reason: null, cases: ($data | map(.[0]) | unique)}
      end
    end
  end
' "$report/bench.csv"); then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"malformed_bench_csv"' \
    "$bench" "$symbolic_cmd" "[]" 0 0 0 0 "null" "null" "$effective_mode"
  echo 'Benchmark CSV validation failed.' >&2
  exit 1
fi

csv_ok=$(printf '%s\n' "$csv_check" | "$jq_bin" -r '.ok')
if [[ $csv_ok != true ]]; then
  csv_reason=$(printf '%s\n' "$csv_check" | "$jq_bin" -r '.reason')
  reason_json=$(printf '%s' "$csv_reason" | "$jq_bin" -R .)
  archive_bytes=$(file_bytes "$report/profile.json.gz")
  archive_sha_json="null"
  if [[ -f $report/profile.json.gz ]]; then
    sha=$(sha256_file "$report/profile.json.gz")
    archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  fi
  write_observation "$report/observation.json" "bench_profile" "invalid" "$reason_json" \
    "$bench" "$symbolic_cmd" "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode"
  printf 'Benchmark CSV invalid (%s): no timed rows recorded.\n' "$csv_reason" >&2
  exit 1
fi
case_names_json=$(printf '%s\n' "$csv_check" | "$jq_bin" -c '.cases')

counts=""
if ! counts=$(validate_profile_archive "$report/profile.json.gz"); then
  archive_bytes=$(file_bytes "$report/profile.json.gz")
  archive_sha_json="null"
  if [[ -f $report/profile.json.gz ]]; then
    sha=$(sha256_file "$report/profile.json.gz")
    archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  fi
  reason_json=$(printf '%s' "$counts" | "$jq_bin" -R .)
  write_observation "$report/observation.json" "bench_profile" "invalid" "$reason_json" \
    "$bench" "$symbolic_cmd" "$case_names_json" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode"
  printf 'samply profile archive validation failed: %s\n' "$counts" >&2
  exit 1
fi

thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
archive_bytes=$(file_bytes "$report/profile.json.gz")
sha=$(sha256_file "$report/profile.json.gz")
archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
write_observation "$report/observation.json" "bench_profile" "measured" "null" \
  "$bench" "$symbolic_cmd" "$case_names_json" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "null" "$effective_mode"
printf 'Sanitized receipt: %s/observation.json\n' "$report"
printf 'Open with: samply load "%s/profile.json.gz"\n' "$report"
