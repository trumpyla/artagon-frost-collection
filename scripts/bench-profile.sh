#!/usr/bin/env bash
# Capture the selected single-target release benchmark and its symbols with samply,
# forwarding BENCH_FILTER / BENCH_TAGS / FROST_BENCH_TAGS cleanly, validating
# profile integrity and CSV output, and emitting a sanitized
# frost-bench-profile-observation/v1 receipt + top-symbol hotspot summary while
# keeping raw profiles private.
# Compatible with Bash 3.2+ and 5.x.
set -euo pipefail
export LC_ALL=C

readonly IDENT_RE='^[A-Za-z0-9_][A-Za-z0-9_-]*$'
readonly FILTER_RE='^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$'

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

validate_tag_expr() {
  local expr=$1
  local rest=$expr
  local clause=''
  local body=''
  local key=''
  local raw_rhs=''
  local rhs=''
  local prefix_neg=0
  local alt_rest=''
  local alt=''
  local digits=''

  if [[ ! $expr =~ $FILTER_RE ]]; then
    printf 'error: invalid BENCH_TAGS / FROST_BENCH_TAGS: %q\n' "$expr" >&2
    exit 2
  fi
  while true; do
    if [[ $rest == *';'* ]]; then
      clause=${rest%%;*}
      rest=${rest#*;}
    else
      clause=$rest
      rest=''
    fi
    if [[ -z $clause ]]; then
      printf 'error: empty clause in BENCH_TAGS / FROST_BENCH_TAGS: %q\n' "$expr" >&2
      exit 2
    fi
    prefix_neg=0
    body=$clause
    if [[ $body == no:* ]]; then
      prefix_neg=1
      body=${body#no:}
    fi
    if [[ $body != *'='* ]]; then
      printf 'error: tag clause missing "=" in %q\n' "$clause" >&2
      exit 2
    fi
    key=${body%%=*}
    raw_rhs=${body#*=}
    if [[ $raw_rhs == *'='* ]]; then
      printf 'error: tag clause contains multiple "=" in %q\n' "$clause" >&2
      exit 2
    fi
    case $key in
      family | crate | op | size | role | hit_rate | tier | tag) ;;
      *)
        printf 'error: unknown tag key %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$key" >&2
        exit 2
        ;;
    esac
    rhs=$raw_rhs
    if [[ $rhs == no:* ]]; then
      if ((prefix_neg == 1)); then
        printf 'error: double negation in tag clause %q\n' "$clause" >&2
        exit 2
      fi
      rhs=${rhs#no:}
    fi
    if [[ -z $rhs ]]; then
      printf 'error: missing value in tag clause %q\n' "$clause" >&2
      exit 2
    fi
    alt_rest=$rhs
    while true; do
      if [[ $alt_rest == *'+'* ]]; then
        alt=${alt_rest%%+*}
        alt_rest=${alt_rest#*+}
      else
        alt=$alt_rest
        alt_rest=''
      fi
      if [[ -z $alt || $alt == no:* ]]; then
        printf 'error: invalid value alternative %q in tag clause %q\n' "$alt" "$clause" >&2
        exit 2
      fi
      if [[ $key == size && $alt != none ]]; then
        digits=${alt#n}
        if [[ ! $digits =~ ^[0-9]+$ ]]; then
          printf 'error: invalid size value %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$alt" >&2
          exit 2
        fi
      elif [[ $key == hit_rate && $alt != none ]]; then
        digits=${alt#hit_}
        if [[ ! $digits =~ ^[0-9]+$ ]] || ((10#$digits > 100)); then
          printf 'error: invalid hit_rate value %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$alt" >&2
          exit 2
        fi
      fi
      [[ -z $alt_rest ]] && break
    done
    [[ -z $rest ]] && break
  done
  if [[ $expr == *';' || $expr == *'+' ]]; then
    printf 'error: trailing operator in BENCH_TAGS / FROST_BENCH_TAGS: %q\n' "$expr" >&2
    exit 2
  fi
}

resolve_bench_pkg() {
  local target_name=$1
  local metadata=''
  local pkgs=''
  local count=0
  local found_pkg=''
  local line=''

  metadata=$("$cargo_bin" metadata --format-version 1 --no-deps --locked)
  # shellcheck disable=SC2016
  pkgs=$(printf '%s\n' "$metadata" | "$jq_bin" -r --arg bench "$target_name" '
    (.workspace_members // []) as $ws |
    [
      .packages[] |
      . as $pkg |
      select(($ws | length) == 0 or ($ws | index($pkg.id) != null)) |
      select(any(.targets // [] | .[]; (.kind | index("bench") != null) and .name == $bench)) |
      .name
    ] | unique | .[]
  ')
  while IFS= read -r line; do
    line=${line%$'\r'}
    [[ -z $line ]] && continue
    count=$((count + 1))
    found_pkg=$line
  done <<<"$pkgs"

  if ((count == 0)); then
    printf 'error: unknown BENCH target (not owned by any workspace package): %q\n' "$target_name" >&2
    exit 2
  fi
  if ((count > 1)); then
    printf 'error: ambiguous BENCH target %q owned by multiple packages; set BENCH_PKG\n' "$target_name" >&2
    exit 2
  fi
  printf '%s\n' "$found_pkg"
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

# Extract sanitized top leaf symbols (zero host paths, home dirs, or usernames)
# from a Firefox Profiler / samply JSON archive when symbol tables are present.
extract_top_symbols() {
  local archive_path=$1
  local home_dir=${HOME:-}
  local user_name=${USER:-}
  # shellcheck disable=SC2016
  gzip -dc "$archive_path" | "$jq_bin" -c \
    --arg root "$root" \
    --arg home "$home_dir" \
    --arg user "$user_name" '
    def sanitize_sym:
      tostring |
      (if $root != "" then gsub($root; "<repo>") else . end) |
      (if $home != "" then gsub($home; "<home>") else . end) |
      gsub("/Users/[^/[:space:]:,)]+"; "<user_path>") |
      gsub("/home/[^/[:space:]:,)]+"; "<user_path>") |
      (if $user != "" and ($user | length) >= 3 then gsub($user; "<user>") else . end) |
      gsub("[[:cntrl:]]"; " ") |
      .[0:200];
    [
      (.threads // [])[] |
      . as $t |
      ($t.stringArray // $t.stringTable // []) as $strs |
      ($t.stackTable.frame // []) as $sframes |
      ($t.frameTable.func // []) as $ffuncs |
      ($t.funcTable.name // []) as $fnames |
      ($t.samples.stack // []) as $stacks |
      select(($strs | length) > 0 and ($sframes | length) > 0 and ($ffuncs | length) > 0 and ($fnames | length) > 0 and ($stacks | length) > 0) |
      $stacks[] |
      select(type == "number") |
      ($sframes[.] // null) as $fr |
      select($fr != null) |
      ($ffuncs[$fr] // null) as $fn |
      select($fn != null) |
      ($fnames[$fn] // null) as $si |
      select($si != null) |
      ($strs[$si] // "unknown") |
      sanitize_sym
    ] as $leafs |
    if ($leafs | length) == 0 then [] else
      ($leafs | length) as $tot |
      ($leafs | sort | group_by(.) | map({
        symbol: .[0],
        samples: length,
        pct: (((length * 10000 / $tot) | round) / 100)
      }) | sort_by(-.samples, .symbol) | .[0:15])
    end
  ' 2>/dev/null || printf '[]\n'
}

write_observation() {
  local out_path=$1
  local kind=$2
  local status=$3
  local reason_json=$4
  local pkg_name=$5
  local bench_name=$6
  local symbolic_cmd=$7
  local selectors_json=$8
  local case_names_json=$9
  local proc_exit=${10}
  local thread_count=${11}
  local sample_total=${12}
  local archive_bytes=${13}
  local archive_sha_json=${14}
  local perf_smoke_json=${15}
  local effective_mode=${16}
  local top_symbols_json=${17}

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
    --arg pkg "$pkg_name" \
    --arg bench "$bench_name" \
    --arg symbolic_cmd "$symbolic_cmd" \
    --argjson selectors "$selectors_json" \
    --argjson cases "$case_names_json" \
    --argjson exit_code "$proc_exit" \
    --argjson threads "$thread_count" \
    --argjson samples "$sample_total" \
    --argjson bytes "$archive_bytes" \
    --argjson sha "$archive_sha_json" \
    --argjson perf_smoke "$perf_smoke_json" \
    --argjson top_symbols "$top_symbols_json" \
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
      bench_pkg: $pkg,
      bench_target: $bench,
      selectors: $selectors,
      symbolic_command: $symbolic_cmd,
      case_names: $cases,
      process_exit_code: $exit_code,
      thread_count: $threads,
      sample_total: $samples,
      archive_bytes: $bytes,
      archive_sha256: $sha,
      perf_stat_smoke: $perf_smoke,
      top_symbols: $top_symbols,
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
      "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" "$smoke_rc" 0 0 0 "null" "$perf_smoke_json" "smoke" "[]"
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
      "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke" "[]"
    printf 'samply smoke archive invalid (%s)\n' "$counts" >&2
    exit 1
  fi
  thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
  sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
  archive_bytes=$(file_bytes "$report/smoke.json.gz")
  sha=$(sha256_file "$report/smoke.json.gz")
  archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  write_observation "$report/observation.json" "permission_smoke" "measured" "null" \
    "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke" "[]"
  printf 'Smoke receipt written to %s/observation.json\n' "$report"
  exit 0
fi

bench=${BENCH:-ordered_sets}
bench_pkg=${BENCH_PKG:-}
raw_bench_filter=${BENCH_FILTER:-}
raw_frost_filter=${FROST_BENCH_FILTER:-}
raw_bench_tags=${BENCH_TAGS:-}
raw_frost_tags=${FROST_BENCH_TAGS:-}
raw_bench_scaling=${BENCH_SCALING:-}
raw_frost_scaling=${FROST_BENCH_SCALING:-}

if [[ ! $bench =~ $IDENT_RE ]]; then
  printf 'error: invalid BENCH target name: %q\n' "$bench" >&2
  exit 2
fi
if [[ -n $bench_pkg && ! $bench_pkg =~ $IDENT_RE ]]; then
  printf 'error: invalid BENCH_PKG name: %q\n' "$bench_pkg" >&2
  exit 2
fi
if [[ -n $raw_bench_filter && -n $raw_frost_filter && $raw_bench_filter != "$raw_frost_filter" ]]; then
  printf 'error: BENCH_FILTER (%q) disagrees with FROST_BENCH_FILTER (%q)\n' \
    "$raw_bench_filter" "$raw_frost_filter" >&2
  exit 2
fi
effective_filter=${raw_bench_filter:-$raw_frost_filter}
if [[ -n $effective_filter && ! $effective_filter =~ $FILTER_RE ]]; then
  printf 'error: invalid BENCH_FILTER / FROST_BENCH_FILTER: %q\n' "$effective_filter" >&2
  exit 2
fi
if [[ -n $raw_bench_tags && -n $raw_frost_tags && $raw_bench_tags != "$raw_frost_tags" ]]; then
  printf 'error: BENCH_TAGS (%q) disagrees with FROST_BENCH_TAGS (%q)\n' \
    "$raw_bench_tags" "$raw_frost_tags" >&2
  exit 2
fi
effective_tags=${raw_bench_tags:-$raw_frost_tags}
if [[ -n $effective_tags ]]; then
  validate_tag_expr "$effective_tags"
fi
if [[ -n $raw_bench_scaling && $raw_bench_scaling != 0 && $raw_bench_scaling != 1 ]]; then
  printf 'error: BENCH_SCALING must be empty, 0, or 1: %q\n' "$raw_bench_scaling" >&2
  exit 2
fi
if [[ -n $raw_frost_scaling && $raw_frost_scaling != 0 && $raw_frost_scaling != 1 ]]; then
  printf 'error: FROST_BENCH_SCALING must be empty, 0, or 1: %q\n' "$raw_frost_scaling" >&2
  exit 2
fi
if [[ -n $raw_bench_scaling && -n $raw_frost_scaling && $raw_bench_scaling != "$raw_frost_scaling" ]]; then
  printf 'error: BENCH_SCALING (%q) disagrees with FROST_BENCH_SCALING (%q)\n' \
    "$raw_bench_scaling" "$raw_frost_scaling" >&2
  exit 2
fi
effective_scaling=${raw_bench_scaling:-$raw_frost_scaling}

if [[ -z $bench_pkg ]]; then
  bench_pkg=$(resolve_bench_pkg "$bench")
fi

# shellcheck disable=SC2016
selectors_json=$("$jq_bin" -n \
  --arg pkg "$bench_pkg" \
  --arg bench "$bench" \
  --arg filter "$effective_filter" \
  --arg tags "$effective_tags" \
  --arg scaling "$effective_scaling" \
  '{BENCH_PKG: $pkg, BENCH: $bench, BENCH_FILTER: $filter, FROST_BENCH_TAGS: $tags, BENCH_SCALING: $scaling}')

mkdir -p target/bench-profiles
report=$(mktemp -d "target/bench-profiles/$bench.XXXXXXXX")
printf 'Recording files in %s\n' "$report"
export CARGO_PROFILE_BENCH_DEBUG=line-tables-only
"$cargo_bin" bench --locked --all-features -p "$bench_pkg" --bench "$bench" \
  --no-run --message-format=json-render-diagnostics >"$report/artifacts.jsonl"
# $bench in the expression is jq's bound argument.
# shellcheck disable=SC2016
binary=$("$jq_bin" -ser --arg bench "$bench" '
  [.[] | select(.reason == "compiler-artifact" and .target.name == $bench and
    (.target.kind | index("bench")) and .executable != null) | .executable] | unique |
  if length == 1 then .[0] else error("expected one benchmark executable") end
' "$report/artifacts.jsonl")

effective_mode="full"
if [[ -n $effective_filter || -n $effective_tags ]]; then
  effective_mode="filtered"
fi
symbolic_cmd="make bench-profile BENCH_PKG=$bench_pkg BENCH=$bench"
if [[ -n $effective_filter ]]; then
  symbolic_cmd="$symbolic_cmd BENCH_FILTER=$effective_filter"
fi
if [[ -n $effective_tags ]]; then
  symbolic_cmd="$symbolic_cmd FROST_BENCH_TAGS=$effective_tags"
fi
if [[ $effective_scaling == 1 ]]; then
  symbolic_cmd="$symbolic_cmd BENCH_SCALING=1"
fi
symbolic_cmd="$symbolic_cmd FROST_KACHE=0"

sampler_rc=0
if (
  unset FROST_BENCH_LIST FROST_BENCH_QUICK FROST_BENCH_FILTER FROST_BENCH_TAGS FROST_BENCH_SCALING
  export FROST_BENCH_PKG="$bench_pkg"
  if [[ -n $effective_filter ]]; then
    export FROST_BENCH_FILTER="$effective_filter"
  fi
  if [[ -n $effective_tags ]]; then
    export FROST_BENCH_TAGS="$effective_tags"
  fi
  if [[ $effective_scaling == 1 ]]; then
    export FROST_BENCH_SCALING=1
  fi
  "$sampler" record --save-only -o "$report/profile.json.gz" -- "$binary"
) >"$report/bench.csv"; then
  sampler_rc=0
else
  sampler_rc=$?
fi

if ((sampler_rc != 0)); then
  write_observation "$report/observation.json" "bench_profile" "failed" '"samply_record_failed"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" "$sampler_rc" 0 0 0 "null" "null" "$effective_mode" "[]"
  printf 'samply exited with status %s\n' "$sampler_rc" >&2
  exit "$sampler_rc"
fi

if [[ ! -s $report/bench.csv ]]; then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"empty_bench_csv"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 0 "null" "null" "$effective_mode" "[]"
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
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 0 "null" "null" "$effective_mode" "[]"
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
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "[]"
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
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "[]"
  printf 'samply profile archive validation failed: %s\n' "$counts" >&2
  exit 1
fi

thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
archive_bytes=$(file_bytes "$report/profile.json.gz")
sha=$(sha256_file "$report/profile.json.gz")
archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
top_symbols_json=$(extract_top_symbols "$report/profile.json.gz")

# Write sanitized top-symbol hotspot table alongside observation.json.
# shellcheck disable=SC2016
printf '%s\n' "$top_symbols_json" | "$jq_bin" -r '
  if length == 0 then
    "# No symbol table present in profile archive"
  else
    (["samples", "pct", "symbol"] | @tsv),
    (.[] | [(.samples | tostring), "\(.pct)%", .symbol] | @tsv)
  end
' >"$report/top-symbols.tsv"

write_observation "$report/observation.json" "bench_profile" "measured" "null" \
  "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "$top_symbols_json"
printf 'Sanitized receipt: %s/observation.json\n' "$report"
printf 'Sanitized hotspots: %s/top-symbols.tsv\n' "$report"
printf 'Open with: samply load "%s/profile.json.gz"\n' "$report"
