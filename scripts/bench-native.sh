#!/usr/bin/env bash
# Native workspace benchmark front door (`make bench`, `make bench-list`, `make bench-quick`).
# Compatible with Bash 3.2+ and 5.x (no eval, ${var@Q}, mapfile, or associative arrays).
set -euo pipefail
export LC_ALL=C

readonly IDENT_RE='^[A-Za-z0-9_][A-Za-z0-9_-]*$'
readonly FILTER_RE='^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$'
readonly CSV_HEADER='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'
readonly QUICK_MARKER='# frost-bench mode=quick publishable=false'

usage() {
  printf 'usage: %s {run|list|quick}\n' "$0" >&2
  exit 2
}

now_secs() {
  if command -v perl >/dev/null 2>&1; then
    perl -MTime::HiRes=time -e 'printf "%.6f\n", time'
  else
    date -u '+%s'
  fi
}

elapsed_secs() {
  local start=$1
  local end=$2
  # shellcheck disable=SC2016 # jq variables are intentional.
  "$jq_bin" -n --argjson s "$start" --argjson e "$end" '(($e - $s) * 1000000 | round) / 1000000'
}

sha256_file() {
  local path=$1
  local out=''
  if [[ ! -f $path ]]; then
    printf 'unavailable'
    return 0
  fi
  if command -v shasum >/dev/null 2>&1; then
    out=$(shasum -a 256 "$path")
    printf '%s' "${out%% *}"
  elif command -v sha256sum >/dev/null 2>&1; then
    out=$(sha256sum "$path")
    printf '%s' "${out%% *}"
  else
    printf 'unavailable'
  fi
}

strip_cr() {
  printf '%s' "${1%$'\r'}"
}

write_host_json() {
  local out_path=$1
  local mode=$2
  local publishable=$3
  local compile_s=${4:-null}
  local run_s=${5:-null}
  local utc_now=''
  local git_sha='unknown'
  local git_dirty='unknown'
  local rustc_ver='unknown'
  local cargo_ver='unknown'
  local cpu_model='unknown'
  local os_info='unknown'
  local lock_sha=''

  utc_now=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  if command -v git >/dev/null 2>&1 && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git_sha=$(git rev-parse HEAD 2>/dev/null || printf 'unknown')
    if [[ -n $(git status --porcelain=v1 2>/dev/null || true) ]]; then
      git_dirty='true'
    else
      git_dirty='false'
    fi
  fi
  if command -v "${RUSTC:-rustc}" >/dev/null 2>&1; then
    rustc_ver=$("${RUSTC:-rustc}" -vV 2>/dev/null || printf 'unknown')
  fi
  cargo_ver=$("$cargo_bin" -V 2>/dev/null || printf 'unknown')
  os_info=$(uname -srm 2>/dev/null || printf 'unknown')
  case $(uname -s 2>/dev/null || printf 'unknown') in
    Darwin)
      cpu_model=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || printf 'unknown')
      ;;
    Linux)
      cpu_model=$(awk -F: '/^model name|^Hardware/{gsub(/^[ \t]+/, "", $2); print $2; exit}' /proc/cpuinfo 2>/dev/null || printf 'unknown')
      ;;
    *) ;;
  esac
  lock_sha=$(sha256_file "$root/Cargo.lock")

  # shellcheck disable=SC2016 # jq variables are intentional.
  "$jq_bin" -n \
    --arg schema 'frost-bench-run/v1' \
    --arg mode "$mode" \
    --argjson publishable "$publishable" \
    --arg observed_at "$utc_now" \
    --arg git_sha "$git_sha" \
    --arg git_dirty "$git_dirty" \
    --arg rustc_verbose "$rustc_ver" \
    --arg cargo_version "$cargo_ver" \
    --arg os "$os_info" \
    --arg cpu_model "$cpu_model" \
    --arg cargo_profile "$bench_profile" \
    --arg rustflags "${RUSTFLAGS:-}" \
    --arg encoded_rustflags "${CARGO_ENCODED_RUSTFLAGS:-}" \
    --arg lock_sha256 "$lock_sha" \
    --arg bench_pkg "$bench_pkg" \
    --arg bench_target "$bench_target" \
    --arg bench_filter "$bench_filter" \
    --argjson sample_count 7 \
    --argjson min_batch_ms "$(if [[ $mode == quick ]]; then printf '1'; else printf '4'; fi)" \
    --argjson compile_seconds "$compile_s" \
    --argjson run_seconds "$run_s" \
    '{
      schema: $schema,
      mode: $mode,
      publishable: $publishable,
      observed_at: $observed_at,
      source_revision: $git_sha,
      source_dirty: $git_dirty,
      rustc_verbose: $rustc_verbose,
      cargo_version: $cargo_version,
      os: $os,
      cpu_model: $cpu_model,
      cargo_profile: $cargo_profile,
      rustflags: $rustflags,
      cargo_encoded_rustflags: $encoded_rustflags,
      cargo_lock_sha256: $lock_sha256,
      selectors: {
        BENCH_PKG: $bench_pkg,
        BENCH: $bench_target,
        BENCH_FILTER: $bench_filter
      },
      sample_count: $sample_count,
      min_batch_ms: $min_batch_ms,
      compile_seconds: $compile_seconds,
      run_seconds: $run_seconds
    }' >"$out_path"
}

validate_selectors() {
  if [[ -n $bench_pkg && ! $bench_pkg =~ $IDENT_RE ]]; then
    printf 'error: invalid BENCH_PKG: %q\n' "$bench_pkg" >&2
    exit 2
  fi
  if [[ -n $bench_target && ! $bench_target =~ $IDENT_RE ]]; then
    printf 'error: invalid BENCH: %q\n' "$bench_target" >&2
    exit 2
  fi
  if [[ -n $bench_filter && ! $bench_filter =~ $FILTER_RE ]]; then
    printf 'error: invalid BENCH_FILTER: %q\n' "$bench_filter" >&2
    exit 2
  fi
  case $bench_profile in
    bench | release) ;;
    *)
      printf 'error: unsupported BENCH_PROFILE (must be bench or release): %q\n' "$bench_profile" >&2
      exit 2
      ;;
  esac
  if [[ $mode == quick ]]; then
    if [[ -n $bench_pkg || -n $bench_target || -n $bench_filter ]]; then
      printf 'error: bench-quick rejects BENCH_PKG, BENCH, and BENCH_FILTER selectors\n' >&2
      exit 2
    fi
  fi
}

discover_targets() {
  local metadata=''
  local rows=''
  local line=''
  local pkg=''
  local target=''
  local pkg_dir=''
  local rel_src=''
  local i=0
  local matched_pkg=0
  local -a all_pkgs=()
  local -a all_targets=()
  local -a all_dirs=()
  local -a all_sources=()
  local -a owner_matches=()

  metadata=$("$cargo_bin" metadata --format-version 1 --no-deps --locked)
  # shellcheck disable=SC2016 # jq variables are intentional.
  rows=$(printf '%s\n' "$metadata" | "$jq_bin" -er '
    def slashes: split("\\") | join("/");
    (.workspace_members // []) as $ws |
    [
      .packages[] |
      . as $pkg |
      select(($ws | length) == 0 or ($ws | index($pkg.id) != null)) |
      ($pkg.manifest_path | slashes | rtrimstr("/Cargo.toml")) as $dir |
      .targets[] |
      select(.kind | index("bench") != null) |
      [$pkg.name, .name, $dir, (.src_path | slashes | ltrimstr($dir + "/"))]
    ] |
    sort_by(.[0], .[1]) |
    if length == 0 then error("no workspace bench targets found") else .[] | @tsv end
  ')

  while IFS=$'\t' read -r pkg target pkg_dir rel_src; do
    pkg=$(strip_cr "$pkg")
    target=$(strip_cr "$target")
    pkg_dir=$(strip_cr "$pkg_dir")
    rel_src=$(strip_cr "$rel_src")
    [[ -z $pkg ]] && continue
    all_pkgs+=("$pkg")
    all_targets+=("$target")
    all_dirs+=("$pkg_dir")
    all_sources+=("$rel_src")
  done <<<"$rows"

  if [[ ${#all_pkgs[@]} -eq 0 ]]; then
    printf 'error: no workspace bench targets discovered\n' >&2
    exit 1
  fi

  sel_pkgs=()
  sel_targets=()
  sel_dirs=()
  sel_sources=()

  if [[ -n $bench_pkg ]]; then
    for ((i = 0; i < ${#all_pkgs[@]}; i++)); do
      if [[ ${all_pkgs[$i]} == "$bench_pkg" ]]; then
        matched_pkg=1
        break
      fi
    done
    if [[ $matched_pkg -eq 0 ]]; then
      printf 'error: unknown BENCH_PKG (has no workspace bench targets): %q\n' "$bench_pkg" >&2
      exit 2
    fi
  fi

  if [[ -n $bench_target && -z $bench_pkg ]]; then
    for ((i = 0; i < ${#all_targets[@]}; i++)); do
      if [[ ${all_targets[$i]} == "$bench_target" ]]; then
        owner_matches+=("${all_pkgs[$i]}")
      fi
    done
    if [[ ${#owner_matches[@]} -eq 0 ]]; then
      printf 'error: unknown BENCH target: %q\n' "$bench_target" >&2
      exit 2
    fi
    if [[ ${#owner_matches[@]} -gt 1 ]]; then
      printf 'error: ambiguous BENCH target %q owned by multiple packages (%s); set BENCH_PKG\n' \
        "$bench_target" "${owner_matches[*]}" >&2
      exit 2
    fi
  fi

  for ((i = 0; i < ${#all_pkgs[@]}; i++)); do
    if [[ -n $bench_pkg && ${all_pkgs[$i]} != "$bench_pkg" ]]; then
      continue
    fi
    if [[ -n $bench_target && ${all_targets[$i]} != "$bench_target" ]]; then
      continue
    fi
    sel_pkgs+=("${all_pkgs[$i]}")
    sel_targets+=("${all_targets[$i]}")
    sel_dirs+=("${all_dirs[$i]}")
    sel_sources+=("${all_sources[$i]}")
  done

  if [[ ${#sel_pkgs[@]} -eq 0 ]]; then
    printf 'error: no bench target matches BENCH_PKG=%q BENCH=%q\n' "$bench_pkg" "$bench_target" >&2
    exit 2
  fi
}

# Check whether a package bench-inventory sidecar contains any literal match for bench_filter.
# Returns 0 if matched or if no sidecar exists; returns 1 if sidecar exists and has 0 matches.
sidecar_matches_filter() {
  local pkg_dir=$1
  local rel_src=$2
  local needle=$3
  local sidecar="$pkg_dir/verification/metadata/bench-inventory.json"
  local count=''

  if [[ -z $needle || ! -f $sidecar ]]; then
    return 0
  fi
  # shellcheck disable=SC2016 # jq variables are intentional.
  count=$("$jq_bin" -er --arg target "$rel_src" --arg needle "$needle" '
    (.targets[$target] // []) | map(select(.name | contains($needle))) | length
  ' "$sidecar")
  count=$(strip_cr "$count")
  [[ $count -gt 0 ]]
}

# Validate captured timed CSV rows against formatting, duplicates, and optional sidecar roster.
# Prints valid CSV data rows to stdout and sets `parsed_row_count` and `parsed_names`.
validate_csv_stream() {
  local csv_file=$1
  local pkg_dir=$2
  local rel_src=$3
  local sidecar="$pkg_dir/verification/metadata/bench-inventory.json"
  local line=''
  local row_name=''
  local line_no=0
  local seen='|'
  local registered=''
  local has_sidecar=0
  local field_count=0
  local rest=''

  parsed_row_count=0
  parsed_names=()

  if [[ -f $sidecar ]]; then
    has_sidecar=1
    # shellcheck disable=SC2016 # jq variable is intentional.
    registered=$("$jq_bin" -r --arg target "$rel_src" '
      (.targets[$target] // [])[] | .name
    ' "$sidecar")
  fi

  while IFS= read -r line || [[ -n $line ]]; do
    line=$(strip_cr "$line")
    line_no=$((line_no + 1))
    [[ -z $line ]] && continue
    if [[ $line == "$QUICK_MARKER" ]]; then
      if [[ $mode == quick ]]; then
        continue
      fi
      printf 'error: %s:%d emitted quick-mode marker during %s run\n' "$csv_file" "$line_no" "$mode" >&2
      return 1
    fi
    if [[ $line == '#'* ]]; then
      printf 'error: %s:%d unexpected comment line in CSV output: %s\n' "$csv_file" "$line_no" "$line" >&2
      return 1
    fi
    if [[ $line == "$CSV_HEADER" ]]; then
      continue
    fi
    if [[ $line == case$'\t'* ]]; then
      printf 'error: %s:%d emitted inventory listing line during timed run\n' "$csv_file" "$line_no" >&2
      return 1
    fi
    # Expect exactly 12 comma-separated fields (case,iterations,median,min,max,s1..s7).
    field_count=$(awk -F',' '{print NF}' <<<"$line")
    if [[ $field_count -ne 12 ]]; then
      printf 'error: %s:%d malformed CSV row (expected 12 columns, got %s): %s\n' \
        "$csv_file" "$line_no" "$field_count" "$line" >&2
      return 1
    fi
    row_name=${line%%,*}
    rest=${line#*,}
    if [[ -z $row_name || ! $rest =~ ^[0-9]+(,[0-9]+(\.[0-9]+)?){10}$ ]]; then
      printf 'error: %s:%d invalid numeric fields in CSV row: %s\n' "$csv_file" "$line_no" "$line" >&2
      return 1
    fi
    case $seen in
      *"|$row_name|"*)
        printf 'error: %s:%d duplicate timed case name: %s\n' "$csv_file" "$line_no" "$row_name" >&2
        return 1
        ;;
      *) ;;
    esac
    seen="${seen}${row_name}|"

    if [[ $has_sidecar -eq 1 && -n $registered ]]; then
      if ! grep -F -x -q -- "$row_name" <<<"$registered"; then
        printf 'error: %s:%d unregistered case name not in %s (%s): %s\n' \
          "$csv_file" "$line_no" "$sidecar" "$rel_src" "$row_name" >&2
        return 1
      fi
    fi

    printf '%s\n' "$line"
    parsed_names+=("$row_name")
    parsed_row_count=$((parsed_row_count + 1))
  done <"$csv_file"
}

run_list_mode() {
  local run_dir=''
  local i=0
  local pkg=''
  local target=''
  local pkg_dir=''
  local rel_src=''
  local raw_file=''
  local err_file=''
  local inv_log=''
  local line=''
  local rest=''
  local case_name=''
  local case_timing=''
  local matched_count=0
  local total_targets=0
  local total_cases=0
  local -a matched_lines=()

  mkdir -p "$runs_root"
  run_dir=$(mktemp -d "$runs_root/list-$(date -u '+%Y%m%dT%H%M%SZ').XXXXXXXX")

  for ((i = 0; i < ${#sel_pkgs[@]}; i++)); do
    pkg=${sel_pkgs[$i]}
    target=${sel_targets[$i]}
    pkg_dir=${sel_dirs[$i]}
    rel_src=${sel_sources[$i]}
    raw_file="$run_dir/${pkg}.${target}.list"
    err_file="$run_dir/${pkg}.${target}.stderr"
    inv_log="$run_dir/${pkg}.${target}.inventory.log"

    if ! (
      unset FROST_BENCH_FILTER FROST_BENCH_QUICK
      export FROST_BENCH_LIST=1
      "$cargo_bin" bench --locked --profile "$bench_profile" --all-features -p "$pkg" --bench "$target"
    ) >"$raw_file" 2>"$err_file"; then
      cat "$err_file" >&2
      printf 'error: bench-list failed for %s/%s (artifacts preserved in %s)\n' "$pkg" "$target" "$run_dir" >&2
      exit 1
    fi

    if ! "$cargo_bin" run --locked --manifest-path verification/catalog/Cargo.toml \
      --target-dir "$catalog_target_dir" -- inventory "$rel_src" "$raw_file" --root "$pkg_dir" \
      >"$inv_log" 2>&1; then
      cat "$inv_log" >&2
      printf 'error: inventory parity failed for %s/%s (artifacts preserved in %s)\n' "$pkg" "$target" "$run_dir" >&2
      exit 1
    fi

    matched_lines=()
    while IFS= read -r line || [[ -n $line ]]; do
      line=$(strip_cr "$line")
      case $line in
        case$'\t'*)
          rest=${line#case$'\t'}
          case_name=${rest%%$'\t'*}
          case_timing=${rest#*$'\t'}
          if [[ -z $bench_filter || $case_name == *"$bench_filter"* ]]; then
            matched_lines+=("case"$'\t'"${case_name}"$'\t'"${case_timing}")
          fi
          ;;
        *) ;;
      esac
    done <"$raw_file"

    matched_count=${#matched_lines[@]}
    if [[ -n $bench_filter && $matched_count -eq 0 ]]; then
      continue
    fi
    printf 'target\t%s\t%s\t%d\n' "$pkg" "$target" "$matched_count"
    if [[ $matched_count -gt 0 ]]; then
      printf '%s\n' "${matched_lines[@]}"
    fi
    total_targets=$((total_targets + 1))
    total_cases=$((total_cases + matched_count))
  done

  if [[ $total_cases -eq 0 ]]; then
    printf 'error: bench-list matched zero cases (BENCH_FILTER=%q)\n' "$bench_filter" >&2
    exit 2
  fi
  printf 'summary\t%d\t%d\n' "$total_targets" "$total_cases"
  printf 'bench-list complete: %d targets, %d cases (artifacts: %s)\n' "$total_targets" "$total_cases" "$run_dir" >&2
}

run_full_mode() {
  local run_dir=''
  local i=0
  local pkg=''
  local target=''
  local pkg_dir=''
  local rel_src=''
  local raw_csv=''
  local err_file=''
  local total_rows=0
  local rc=0
  local run_start=''
  local run_end=''
  local run_elapsed=''
  local -a run_pkgs=()
  local -a run_targets=()
  local -a run_dirs=()
  local -a run_sources=()

  for ((i = 0; i < ${#sel_pkgs[@]}; i++)); do
    if sidecar_matches_filter "${sel_dirs[$i]}" "${sel_sources[$i]}" "$bench_filter"; then
      run_pkgs+=("${sel_pkgs[$i]}")
      run_targets+=("${sel_targets[$i]}")
      run_dirs+=("${sel_dirs[$i]}")
      run_sources+=("${sel_sources[$i]}")
    fi
  done

  if [[ ${#run_pkgs[@]} -eq 0 ]]; then
    printf 'error: BENCH_FILTER=%q matched zero registered cases across selected targets\n' "$bench_filter" >&2
    exit 2
  fi

  mkdir -p "$runs_root"
  run_dir=$(mktemp -d "$runs_root/run-$(date -u '+%Y%m%dT%H%M%SZ').XXXXXXXX")
  write_host_json "$run_dir/host.json" 'full' 'true' 'null' 'null'
  printf '%s\n' "$QUICK_MARKER"
  printf '%s\n' "$CSV_HEADER"
  run_start=$(now_secs)

  for ((i = 0; i < ${#run_pkgs[@]}; i++)); do
    pkg=${run_pkgs[$i]}
    target=${run_targets[$i]}
    pkg_dir=${run_dirs[$i]}
    rel_src=${run_sources[$i]}
    raw_csv="$run_dir/${pkg}.${target}.csv"
    err_file="$run_dir/${pkg}.${target}.stderr"

    if (
      unset FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK
      if [[ -n $bench_filter ]]; then
        export FROST_BENCH_FILTER="$bench_filter"
      fi
      "$cargo_bin" bench --locked --profile "$bench_profile" --all-features -p "$pkg" --bench "$target"
    ) >"$raw_csv" 2>"$err_file"; then
      :
    else
      rc=$?
      cat "$err_file" >&2
      printf 'error: benchmark %s/%s exited with status %d (artifacts preserved in %s)\n' \
        "$pkg" "$target" "$rc" "$run_dir" >&2
      exit "$rc"
    fi

    if ! validate_csv_stream "$raw_csv" "$pkg_dir" "$rel_src"; then
      printf 'error: invalid CSV output from %s/%s (artifacts preserved in %s)\n' \
        "$pkg" "$target" "$run_dir" >&2
      exit 1
    fi
    total_rows=$((total_rows + parsed_row_count))
  done

  run_end=$(now_secs)
  run_elapsed=$(elapsed_secs "$run_start" "$run_end")
  write_host_json "$run_dir/host.json" 'full' 'true' 'null' "$run_elapsed"

  if [[ $total_rows -eq 0 ]]; then
    printf 'error: timed benchmark run produced zero CSV rows (BENCH_FILTER=%q; artifacts: %s)\n' \
      "$bench_filter" "$run_dir" >&2
    exit 2
  fi
  printf 'bench complete: %d timed rows in %ss (artifacts: %s)\n' "$total_rows" "$run_elapsed" "$run_dir" >&2
}

# Print the required quick-mode case names for one quick roster target from its sidecar.
expected_quick_cases() {
  local pkg_dir=$1
  local target=$2
  local rel_src=$3
  local sidecar="$pkg_dir/verification/metadata/bench-inventory.json"
  local expr=''

  if [[ ! -f $sidecar ]]; then
    return 0
  fi
  # shellcheck disable=SC2016 # $target is a jq bound variable.
  case $target in
    hashed_collections | bags_multimaps_bimaps)
      expr='(.targets[$target] // [])[] | .name | select(contains(".n64."))'
      ;;
    ordered_sets)
      expr='(.targets[$target] // [])[] | .name | select(startswith("ordered.balanced_interleaved_miss."))'
      ;;
    adaptive_maps)
      expr='(.targets[$target] // [])[] | .name | select(contains("4096"))'
      ;;
    set_operations)
      expr='(.targets[$target] // [])[] | .name | select(startswith("ordered.128.") or startswith("hash.skew_65536_64."))'
      ;;
    performance_review)
      expr='(.targets[$target] // [])[] | .name | select(. == "adaptive.hash.8.entry_hit" or . == "adaptive.ordered.8.entry_hit")'
      ;;
    snapshots)
      expr='(.targets[$target] // [])[] | .name | select(contains(".1_readers."))'
      ;;
    *)
      printf 'error: unexpected quick target: %s\n' "$target" >&2
      exit 1
      ;;
  esac
  "$jq_bin" -r --arg target "$rel_src" "$expr" "$sidecar"
}

run_quick_mode() {
  local -a q_pkgs=(
    'frost-stored'
    'frost-stored'
    'frost-stored'
    'frost-stored'
    'frost-collections'
    'frost-collections'
    'frost-concurrent'
  )
  local -a q_targets=(
    'hashed_collections'
    'bags_multimaps_bimaps'
    'ordered_sets'
    'adaptive_maps'
    'set_operations'
    'performance_review'
    'snapshots'
  )
  local -a q_dirs=()
  local -a q_sources=()
  local run_dir=''
  local i=0
  local j=0
  local found=0
  local pkg=''
  local target=''
  local pkg_dir=''
  local rel_src=''
  local raw_csv=''
  local err_file=''
  local compile_start=''
  local compile_end=''
  local compile_s=''
  local run_start=''
  local run_end=''
  local run_s=''
  local total_rows=0
  local rc=0
  local expected_list=''
  local expected_file=''
  local actual_file=''

  for ((i = 0; i < ${#q_pkgs[@]}; i++)); do
    found=0
    for ((j = 0; j < ${#sel_pkgs[@]}; j++)); do
      if [[ ${sel_pkgs[$j]} == "${q_pkgs[$i]}" && ${sel_targets[$j]} == "${q_targets[$i]}" ]]; then
        q_dirs+=("${sel_dirs[$j]}")
        q_sources+=("${sel_sources[$j]}")
        found=1
        break
      fi
    done
    if [[ $found -eq 0 ]]; then
      printf 'error: required quick target %s/%s not found in workspace metadata\n' \
        "${q_pkgs[$i]}" "${q_targets[$i]}" >&2
      exit 1
    fi
  done

  mkdir -p "$runs_root"
  run_dir=$(mktemp -d "$runs_root/quick-$(date -u '+%Y%m%dT%H%M%SZ').XXXXXXXX")

  # Separate compile phase from warm execution time.
  compile_start=$(now_secs)
  for ((i = 0; i < ${#q_pkgs[@]}; i++)); do
    pkg=${q_pkgs[$i]}
    target=${q_targets[$i]}
    err_file="$run_dir/${pkg}.${target}.compile.stderr"
    if (
      unset FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK
      "$cargo_bin" bench --locked --profile "$bench_profile" --all-features \
        -p "$pkg" --bench "$target" --no-run
    ) >/dev/null 2>"$err_file"; then
      :
    else
      rc=$?
      cat "$err_file" >&2
      printf 'error: quick compile failed for %s/%s (exit %d; artifacts preserved in %s)\n' \
        "$pkg" "$target" "$rc" "$run_dir" >&2
      exit "$rc"
    fi
  done
  compile_end=$(now_secs)
  compile_s=$(elapsed_secs "$compile_start" "$compile_end")

  printf '%s\n' "$QUICK_MARKER"
  printf '%s\n' "$CSV_HEADER"
  run_start=$(now_secs)
  for ((i = 0; i < ${#q_pkgs[@]}; i++)); do
    pkg=${q_pkgs[$i]}
    target=${q_targets[$i]}
    pkg_dir=${q_dirs[$i]}
    rel_src=${q_sources[$i]}
    raw_csv="$run_dir/${pkg}.${target}.csv"
    err_file="$run_dir/${pkg}.${target}.stderr"

    if (
      unset FROST_BENCH_LIST FROST_BENCH_FILTER
      export FROST_BENCH_QUICK=1
      "$cargo_bin" bench --locked --profile "$bench_profile" --all-features -p "$pkg" --bench "$target"
    ) >"$raw_csv" 2>"$err_file"; then
      :
    else
      rc=$?
      cat "$err_file" >&2
      printf 'error: quick benchmark %s/%s exited with status %d (artifacts preserved in %s)\n' \
        "$pkg" "$target" "$rc" "$run_dir" >&2
      exit "$rc"
    fi

    if ! validate_csv_stream "$raw_csv" "$pkg_dir" "$rel_src"; then
      printf 'error: invalid quick CSV from %s/%s (artifacts preserved in %s)\n' \
        "$pkg" "$target" "$run_dir" >&2
      exit 1
    fi

    expected_list=$(expected_quick_cases "$pkg_dir" "$target" "$rel_src")
    if [[ -n $expected_list ]]; then
      expected_file="$run_dir/${pkg}.${target}.expected"
      actual_file="$run_dir/${pkg}.${target}.actual"
      printf '%s\n' "$expected_list" | tr -d '\r' | sort >"$expected_file"
      if [[ ${#parsed_names[@]} -gt 0 ]]; then
        printf '%s\n' "${parsed_names[@]}" | sort >"$actual_file"
      else
        : >"$actual_file"
      fi
      if ! diff -u "$expected_file" "$actual_file" >&2; then
        printf 'error: quick roster mismatch for %s/%s (artifacts preserved in %s)\n' \
          "$pkg" "$target" "$run_dir" >&2
        exit 1
      fi
    elif [[ $parsed_row_count -eq 0 ]]; then
      printf 'error: quick benchmark %s/%s produced zero rows\n' "$pkg" "$target" >&2
      exit 1
    fi
    total_rows=$((total_rows + parsed_row_count))
  done
  run_end=$(now_secs)
  run_s=$(elapsed_secs "$run_start" "$run_end")

  write_host_json "$run_dir/host.json" 'quick' 'false' "$compile_s" "$run_s"
  printf 'bench-quick complete (NON-PUBLISHABLE SMOKE): %d rows, compile=%ss, warm_run=%ss (artifacts: %s)\n' \
    "$total_rows" "$compile_s" "$run_s" "$run_dir" >&2
}

main() {
  if [[ $# -ne 1 ]]; then
    usage
  fi
  mode=$1
  case $mode in
    run | list | quick) ;;
    *) usage ;;
  esac

  local script_dir=''
  script_dir=$(cd "$(dirname "$0")" && pwd -P)
  root=$(cd "$script_dir/.." && pwd -P)
  cd "$root"

  cargo_bin=${CARGO:-cargo}
  jq_bin=${JQ:-jq}
  catalog_target_dir=${CATALOG_TARGET_DIR:-target/catalog}
  runs_root=${BENCH_RUNS_DIR:-target/bench-runs}
  bench_pkg=${BENCH_PKG:-}
  bench_target=${BENCH:-}
  bench_filter=${BENCH_FILTER:-}
  bench_profile=${BENCH_PROFILE:-bench}

  validate_selectors
  discover_targets

  case $mode in
    list) run_list_mode ;;
    run) run_full_mode ;;
    quick) run_quick_mode ;;
    *) usage ;;
  esac
}

main "$@"
