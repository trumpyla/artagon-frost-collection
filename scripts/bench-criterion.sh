#!/usr/bin/env bash
# Isolated Criterion 0.5.1 pilot paired comparison (`make bench-criterion`, `frost-d1s`).
# Compares `ordered.balanced_65536.frost_count` (exact answer 21,846) across >= 5
# alternating serial rounds against the native `frost-stored` `ordered_sets` control.
# Compatible with Bash 3.2+ and 5.x (no eval, ${var@Q}, mapfile, or associative arrays).
set -euo pipefail
export LC_ALL=C

readonly PILOT_CASE='ordered.balanced_65536.frost_count'
readonly PILOT_MANIFEST='verification/criterion-pilot/Cargo.toml'
readonly PILOT_LOCK='verification/criterion-pilot/Cargo.lock'
readonly PILOT_SOURCE='verification/criterion-pilot/benches/ordered_set.rs'
readonly CSV_HEADER='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'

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

file_bytes() {
  local path=$1
  local sz=''
  sz=$(wc -c <"$path")
  printf '%s' "${sz//[[:space:]]/}"
}

strip_cr() {
  printf '%s' "${1%$'\r'}"
}

extract_bench_executable() {
  local artifacts_file=$1
  local target_name=$2
  local exe=''
  # shellcheck disable=SC2016 # $target is a jq bound variable.
  exe=$("$jq_bin" -ser --arg target "$target_name" '
    [
      .[] |
      select(
        .reason == "compiler-artifact" and
        .target.name == $target and
        (.target.kind | index("bench") != null) and
        (.executable | type == "string")
      ) | .executable
    ] | unique |
    if length == 1 then .[0] else error("expected exactly one bench executable for \($target)") end
  ' "$artifacts_file")
  strip_cr "$exe"
}

run_native_arm() {
  local round=$1
  local native_exe=$2
  local run_dir=$3
  local out_csv="$run_dir/native-round-${round}.csv"
  local out_err="$run_dir/native-round-${round}.stderr"
  local t0=''
  local t1=''
  local data_lines=''
  local line_count=0
  local row_name=''

  t0=$(now_secs)
  if ! (
    cd "$root/crates/frost-stored"
    unset FROST_BENCH_LIST FROST_BENCH_QUICK
    export FROST_BENCH_FILTER="$PILOT_CASE"
    "$native_exe" --bench
  ) >"$out_csv" 2>"$out_err"; then
    cat "$out_err" >&2
    printf 'error: native pilot round %d failed (artifacts: %s)\n' "$round" "$run_dir" >&2
    exit 1
  fi
  t1=$(now_secs)
  native_proc_s=$(elapsed_secs "$t0" "$t1")

  data_lines=$(awk -v hdr="$CSV_HEADER" 'NF > 0 && $0 != hdr { print }' "$out_csv")
  if [[ -z $data_lines ]]; then
    printf 'error: native pilot round %d emitted zero CSV rows\n' "$round" >&2
    exit 1
  fi
  line_count=$(printf '%s\n' "$data_lines" | wc -l)
  line_count=${line_count//[[:space:]]/}
  if [[ $line_count -ne 1 ]]; then
    printf 'error: native pilot round %d expected 1 row, got %s\n' "$round" "$line_count" >&2
    exit 1
  fi
  row_name=${data_lines%%,*}
  if [[ $row_name != "$PILOT_CASE" ]]; then
    printf 'error: native pilot round %d emitted unexpected case %q\n' "$round" "$row_name" >&2
    exit 1
  fi
  native_round_row=$data_lines
}

run_criterion_arm() {
  local round=$1
  local pilot_exe=$2
  local run_dir=$3
  local crit_home="$run_dir/criterion-home-round-${round}"
  local out_log="$run_dir/criterion-round-${round}.stdout"
  local out_err="$run_dir/criterion-round-${round}.stderr"
  local t0=''
  local t1=''
  local sample_json="$crit_home/$PILOT_CASE/new/sample.json"
  local estimates_json="$crit_home/$PILOT_CASE/new/estimates.json"

  mkdir -p "$crit_home"
  t0=$(now_secs)
  if ! (
    cd "$root/verification/criterion-pilot"
    unset FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK
    export CRITERION_HOME="$crit_home"
    "$pilot_exe" --bench
  ) >"$out_log" 2>"$out_err"; then
    cat "$out_err" >&2
    printf 'error: criterion pilot round %d failed (artifacts: %s)\n' "$round" "$run_dir" >&2
    exit 1
  fi
  t1=$(now_secs)
  crit_proc_s=$(elapsed_secs "$t0" "$t1")

  if [[ ! -s $sample_json || ! -s $estimates_json ]]; then
    printf 'error: criterion pilot round %d missing sample.json or estimates.json under %s\n' \
      "$round" "$crit_home" >&2
    exit 1
  fi
  if ! "$jq_bin" -e '(.iters | type == "array") and (.times | type == "array") and (.iters | length) > 0 and (.iters | length) == (.times | length)' "$sample_json" >/dev/null; then
    printf 'error: malformed criterion sample.json in round %d: %s\n' "$round" "$sample_json" >&2
    exit 1
  fi
  if ! "$jq_bin" -e '(.median.point_estimate | type == "number") and (.mean.point_estimate | type == "number")' "$estimates_json" >/dev/null; then
    printf 'error: malformed criterion estimates.json in round %d: %s\n' "$round" "$estimates_json" >&2
    exit 1
  fi
  crit_sample_path=$sample_json
  crit_estimates_path=$estimates_json
}

main() {
  if [[ $# -ne 0 ]]; then
    printf 'usage: %s (takes no positional arguments; rejects BENCH/BENCH_PKG/BENCH_FILTER)\n' "$0" >&2
    exit 2
  fi
  if [[ -n ${BENCH_PKG:-} || -n ${BENCH:-} || -n ${BENCH_FILTER:-} ]]; then
    printf 'error: bench-criterion rejects BENCH_PKG, BENCH, and BENCH_FILTER selectors\n' >&2
    exit 2
  fi

  local rounds=${CRITERION_ROUNDS:-5}
  local cold_rounds=${CRITERION_COLD_ROUNDS:-3}
  local rounds_re='^[1-9][0-9]*$'
  if [[ ! $rounds =~ $rounds_re ]] || ((10#$rounds < 5)); then
    printf 'error: CRITERION_ROUNDS must be a base-10 integer >= 5 without leading zeroes (got: %q)\n' "$rounds" >&2
    exit 2
  fi
  if [[ ! $cold_rounds =~ $rounds_re ]] || ((10#$cold_rounds < 3)); then
    printf 'error: CRITERION_COLD_ROUNDS must be a base-10 integer >= 3 without leading zeroes (got: %q)\n' "$cold_rounds" >&2
    exit 2
  fi
  rounds=$((10#$rounds))
  cold_rounds=$((10#$cold_rounds))

  local script_dir=''
  script_dir=$(cd "$(dirname "$0")" && pwd -P)
  root=$(cd "$script_dir/.." && pwd -P)
  cd "$root"

  cargo_bin=${CARGO:-cargo}
  jq_bin=${JQ:-jq}
  catalog_target_dir=${CATALOG_TARGET_DIR:-target/catalog}
  runs_root=${CRITERION_RUNS_DIR:-target/bench-criterion}
  if [[ $runs_root != /* ]]; then
    runs_root="$root/$runs_root"
  fi
  if [[ $catalog_target_dir != /* ]]; then
    catalog_target_dir="$root/$catalog_target_dir"
  fi

  if [[ ! -f $PILOT_MANIFEST ]]; then
    printf 'error: pilot manifest missing: %s\n' "$PILOT_MANIFEST" >&2
    exit 1
  fi
  if [[ ! -s $PILOT_LOCK ]]; then
    printf 'error: pilot lockfile missing or empty: %s\n' "$PILOT_LOCK" >&2
    exit 1
  fi

  local root_toml_before=''
  local root_lock_before=''
  local pilot_lock_sha=''
  root_toml_before=$(sha256_file "$root/Cargo.toml")
  root_lock_before=$(sha256_file "$root/Cargo.lock")
  pilot_lock_sha=$(sha256_file "$root/$PILOT_LOCK")

  mkdir -p "$runs_root"
  local run_dir=''
  run_dir=$(mktemp -d "$runs_root/pilot-$(date -u '+%Y%m%dT%H%M%SZ').XXXXXXXX")

  # Pre-fetch pilot dependencies separately from compile timing when online.
  if [[ ${CRITERION_OFFLINE:-0} != 1 ]]; then
    if [[ -z ${CARGO_HTTP_CAINFO:-} && -n ${SSL_CERT_FILE:-} && -f ${SSL_CERT_FILE:-} ]]; then
      export CARGO_HTTP_CAINFO="$SSL_CERT_FILE"
    fi
    "$cargo_bin" fetch --locked --manifest-path "$PILOT_MANIFEST" \
      >"$run_dir/fetch.stdout" 2>"$run_dir/fetch.stderr"
  fi

  # Alternating cold and warm isolated builds (`>= 3` rounds) with compiler
  # caching and incremental builds disabled, removing build-order bias.
  local build_rounds_jsonl="$run_dir/build-rounds.jsonl"
  : >"$build_rounds_jsonl"

  local t0=''
  local t1=''
  local pilot_cold_s=''
  local pilot_warm_s=''
  local native_cold_s=''
  local native_warm_s=''
  local pilot_exe=''
  local native_exe=''
  local pilot_target=''
  local native_target=''
  local br=1
  local build_order=''

  for ((br = 1; br <= cold_rounds; br++)); do
    pilot_target="$run_dir/target-pilot-$br"
    native_target="$run_dir/target-native-$br"
    mkdir -p "$pilot_target" "$native_target"

    if [[ $((br % 2)) -eq 1 ]]; then
      build_order='pilot_then_native'
      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$pilot_target"
        "$cargo_bin" bench --offline --locked --profile bench --manifest-path "$PILOT_MANIFEST" \
          --bench ordered_set --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/pilot-cold-$br.jsonl" 2>"$run_dir/pilot-cold-$br.stderr"
      t1=$(now_secs)
      pilot_cold_s=$(elapsed_secs "$t0" "$t1")
      pilot_exe=$(extract_bench_executable "$run_dir/pilot-cold-$br.jsonl" 'ordered_set')

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$pilot_target"
        "$cargo_bin" bench --offline --locked --profile bench --manifest-path "$PILOT_MANIFEST" \
          --bench ordered_set --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/pilot-warm-$br.jsonl" 2>"$run_dir/pilot-warm-$br.stderr"
      t1=$(now_secs)
      pilot_warm_s=$(elapsed_secs "$t0" "$t1")

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$native_target"
        "$cargo_bin" bench --offline --locked --profile bench -p frost-stored --features std \
          --bench ordered_sets --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/native-cold-$br.jsonl" 2>"$run_dir/native-cold-$br.stderr"
      t1=$(now_secs)
      native_cold_s=$(elapsed_secs "$t0" "$t1")
      native_exe=$(extract_bench_executable "$run_dir/native-cold-$br.jsonl" 'ordered_sets')

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$native_target"
        "$cargo_bin" bench --offline --locked --profile bench -p frost-stored --features std \
          --bench ordered_sets --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/native-warm-$br.jsonl" 2>"$run_dir/native-warm-$br.stderr"
      t1=$(now_secs)
      native_warm_s=$(elapsed_secs "$t0" "$t1")
    else
      build_order='native_then_pilot'
      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$native_target"
        "$cargo_bin" bench --offline --locked --profile bench -p frost-stored --features std \
          --bench ordered_sets --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/native-cold-$br.jsonl" 2>"$run_dir/native-cold-$br.stderr"
      t1=$(now_secs)
      native_cold_s=$(elapsed_secs "$t0" "$t1")
      native_exe=$(extract_bench_executable "$run_dir/native-cold-$br.jsonl" 'ordered_sets')

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$native_target"
        "$cargo_bin" bench --offline --locked --profile bench -p frost-stored --features std \
          --bench ordered_sets --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/native-warm-$br.jsonl" 2>"$run_dir/native-warm-$br.stderr"
      t1=$(now_secs)
      native_warm_s=$(elapsed_secs "$t0" "$t1")

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$pilot_target"
        "$cargo_bin" bench --offline --locked --profile bench --manifest-path "$PILOT_MANIFEST" \
          --bench ordered_set --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/pilot-cold-$br.jsonl" 2>"$run_dir/pilot-cold-$br.stderr"
      t1=$(now_secs)
      pilot_cold_s=$(elapsed_secs "$t0" "$t1")
      pilot_exe=$(extract_bench_executable "$run_dir/pilot-cold-$br.jsonl" 'ordered_set')

      t0=$(now_secs)
      (
        export CARGO_INCREMENTAL=0 RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' KACHE_DISABLED=1
        export CARGO_TARGET_DIR="$pilot_target"
        "$cargo_bin" bench --offline --locked --profile bench --manifest-path "$PILOT_MANIFEST" \
          --bench ordered_set --no-run --message-format=json-render-diagnostics
      ) >"$run_dir/pilot-warm-$br.jsonl" 2>"$run_dir/pilot-warm-$br.stderr"
      t1=$(now_secs)
      pilot_warm_s=$(elapsed_secs "$t0" "$t1")
    fi

    # shellcheck disable=SC2016 # jq variables are intentional.
    "$jq_bin" -nc \
      --argjson round "$br" \
      --arg order "$build_order" \
      --argjson pilot_cold_s "$pilot_cold_s" \
      --argjson pilot_warm_s "$pilot_warm_s" \
      --argjson native_cold_s "$native_cold_s" \
      --argjson native_warm_s "$native_warm_s" \
      '{
        round: $round,
        order: $order,
        pilot_cold_seconds: $pilot_cold_s,
        pilot_warm_seconds: $pilot_warm_s,
        native_cold_seconds: $native_cold_s,
        native_warm_seconds: $native_warm_s
      }' >>"$build_rounds_jsonl"

    # Reclaim intermediate cold-build target dirs immediately to keep disk low;
    # retain only the final round's compiled binaries for timed execution.
    if [[ $br -lt $cold_rounds ]]; then
      rm -rf "$pilot_target" "$native_target"
    fi
  done

  local build_medians=''
  # shellcheck disable=SC2016 # jq variables are intentional.
  build_medians=$("$jq_bin" -s '
    def med($arr):
      ($arr | sort) as $s |
      ($s | length) as $n |
      if $n == 0 then null
      elif ($n % 2) == 1 then $s[($n - 1) / 2]
      else ($s[$n / 2 - 1] + $s[$n / 2]) / 2 end;
    {
      pilot_cold_s: med(map(.pilot_cold_seconds)),
      pilot_warm_s: med(map(.pilot_warm_seconds)),
      native_cold_s: med(map(.native_cold_seconds)),
      native_warm_s: med(map(.native_warm_seconds))
    }
  ' "$build_rounds_jsonl")
  pilot_cold_s=$(printf '%s\n' "$build_medians" | "$jq_bin" -r '.pilot_cold_s')
  pilot_warm_s=$(printf '%s\n' "$build_medians" | "$jq_bin" -r '.pilot_warm_s')
  native_cold_s=$(printf '%s\n' "$build_medians" | "$jq_bin" -r '.native_cold_s')
  native_warm_s=$(printf '%s\n' "$build_medians" | "$jq_bin" -r '.native_warm_s')

  # Verify exact listing parity across Frost adapter, Criterion terse list, and native control.
  local pilot_frost_list="$run_dir/pilot.frost.list"
  local pilot_terse_list="$run_dir/pilot.terse.list"
  local native_list="$run_dir/native.frost.list"

  (
    unset FROST_BENCH_FILTER FROST_BENCH_QUICK
    export FROST_BENCH_LIST=1
    "$pilot_exe"
  ) >"$pilot_frost_list" 2>"$run_dir/pilot-list.stderr"

  (
    unset FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK
    "$pilot_exe" --list --format terse
  ) >"$pilot_terse_list" 2>"$run_dir/pilot-terse.stderr"

  (
    unset FROST_BENCH_FILTER FROST_BENCH_QUICK
    export FROST_BENCH_LIST=1
    "$native_exe"
  ) >"$native_list" 2>"$run_dir/native-list.stderr"

  local expected_tsv="case"$'\t'"${PILOT_CASE}"$'\t'"operation"
  local expected_terse="${PILOT_CASE}: benchmark"
  local actual_tsv=''
  local actual_terse=''
  actual_tsv=$(strip_cr "$(cat "$pilot_frost_list")")
  actual_terse=$(strip_cr "$(cat "$pilot_terse_list")")

  if [[ $actual_tsv != "$expected_tsv" ]]; then
    printf 'error: pilot FROST_BENCH_LIST mismatch: got %q, expected %q\n' "$actual_tsv" "$expected_tsv" >&2
    exit 1
  fi
  if [[ $actual_terse != "$expected_terse" ]]; then
    printf 'error: pilot --list --format terse mismatch: got %q, expected %q\n' "$actual_terse" "$expected_terse" >&2
    exit 1
  fi
  if ! grep -F -x -q -- "$expected_tsv" "$native_list"; then
    printf 'error: native ordered_sets listing missing %s\n' "$PILOT_CASE" >&2
    exit 1
  fi

  local catalog_inventory_status='skipped_no_root_sidecar'
  if [[ -f verification/metadata/bench-inventory.json ]]; then
    "$cargo_bin" run --locked --manifest-path verification/catalog/Cargo.toml \
      --target-dir "$catalog_target_dir" -- inventory "$PILOT_SOURCE" "$pilot_frost_list" --root . \
      >"$run_dir/catalog-inventory.log" 2>&1
    catalog_inventory_status='verified'
  fi

  local samples_csv="$run_dir/samples.csv"
  printf 'runner,round,sample_index,iterations,ns_per_iteration\n' >"$samples_csv"

  local rounds_jsonl="$run_dir/rounds.jsonl"
  : >"$rounds_jsonl"

  local r=1
  local order=''
  local native_median=''
  local native_min=''
  local native_max=''
  local native_iters=''
  local crit_samples_summary=''
  local native_row_csv=''
  local idx=0
  local sample_val=''
  local -a csv_cols=()

  for ((r = 1; r <= rounds; r++)); do
    native_proc_s=''
    native_round_row=''
    crit_proc_s=''
    crit_sample_path=''
    crit_estimates_path=''

    if [[ $((r % 2)) -eq 1 ]]; then
      order='native_then_criterion'
      run_native_arm "$r" "$native_exe" "$run_dir"
      run_criterion_arm "$r" "$pilot_exe" "$run_dir"
    else
      order='criterion_then_native'
      run_criterion_arm "$r" "$pilot_exe" "$run_dir"
      run_native_arm "$r" "$native_exe" "$run_dir"
    fi

    # Append normalized native samples.
    IFS=',' read -r -a csv_cols <<<"$native_round_row"
    native_iters=${csv_cols[1]}
    native_median=${csv_cols[2]}
    native_min=${csv_cols[3]}
    native_max=${csv_cols[4]}
    for ((idx = 0; idx < 7; idx++)); do
      sample_val=${csv_cols[$((5 + idx))]}
      printf 'native,%d,%d,%s,%s\n' "$r" "$idx" "$native_iters" "$sample_val" >>"$samples_csv"
    done

    # Append normalized Criterion samples (`times[i] / iters[i]`).
    # shellcheck disable=SC2016 # jq variables are intentional.
    "$jq_bin" -r --argjson round "$r" '
      range(0; .iters | length) as $i |
      "criterion,\($round),\($i),\(.iters[$i]),\(.times[$i] / .iters[$i])"
    ' "$crit_sample_path" >>"$samples_csv"

    # shellcheck disable=SC2016 # jq variables are intentional.
    crit_samples_summary=$("$jq_bin" -c \
      --slurpfile est "$crit_estimates_path" \
      --argjson round "$r" \
      --arg order "$order" \
      --argjson native_proc_s "$native_proc_s" \
      --argjson crit_proc_s "$crit_proc_s" \
      --argjson native_median_ns "$native_median" \
      --argjson native_min_ns "$native_min" \
      --argjson native_max_ns "$native_max" \
      --argjson native_iters "$native_iters" \
      --arg native_csv_sha "$(sha256_file "$run_dir/native-round-${r}.csv")" \
      --arg crit_sample_sha "$(sha256_file "$crit_sample_path")" \
      --arg crit_estimates_sha "$(sha256_file "$crit_estimates_path")" \
      '
        . as $s |
        ([range(0; $s.iters | length) | ($s.times[.] / $s.iters[.])] | sort) as $per_iter |
        ($per_iter | length) as $len |
        (if ($len % 2) == 1 then $per_iter[($len - 1) / 2] else ($per_iter[$len / 2 - 1] + $per_iter[$len / 2]) / 2 end) as $crit_sample_median |
        {
          round: $round,
          order: $order,
          native: {
            process_seconds: $native_proc_s,
            iterations: $native_iters,
            median_ns: $native_median_ns,
            min_ns: $native_min_ns,
            max_ns: $native_max_ns,
            raw_csv_sha256: $native_csv_sha
          },
          criterion: {
            process_seconds: $crit_proc_s,
            sampling_mode: ($s.sampling_mode // "unknown"),
            sample_count: $len,
            sample_median_ns: $crit_sample_median,
            sample_min_ns: $per_iter[0],
            sample_max_ns: $per_iter[$len - 1],
            estimate_median_ns: $est[0].median.point_estimate,
            estimate_mean_ns: $est[0].mean.point_estimate,
            raw_sample_sha256: $crit_sample_sha,
            raw_estimates_sha256: $crit_estimates_sha
          },
          paired_diff_ns: ($crit_sample_median - $native_median_ns),
          paired_ratio: ($crit_sample_median / $native_median_ns),
          process_time_ratio: (if $native_proc_s > 0 then ($crit_proc_s / $native_proc_s) else null end)
        }
      ' "$crit_sample_path")
    printf '%s\n' "$crit_samples_summary" >>"$rounds_jsonl"
    native_row_csv=$native_round_row
  done

  local root_toml_after=''
  local root_lock_after=''
  root_toml_after=$(sha256_file "$root/Cargo.toml")
  root_lock_after=$(sha256_file "$root/Cargo.lock")
  if [[ $root_toml_before != "$root_toml_after" || $root_lock_before != "$root_lock_after" ]]; then
    printf 'error: root Cargo.toml or Cargo.lock changed during criterion pilot\n' >&2
    exit 1
  fi

  local pilot_bin_bytes=''
  local native_bin_bytes=''
  pilot_bin_bytes=$(file_bytes "$pilot_exe")
  native_bin_bytes=$(file_bytes "$native_exe")

  local utc_now=''
  local git_sha='unknown'
  local git_dirty='unknown'
  local rustc_ver='unknown'
  local cargo_ver='unknown'
  local os_info='unknown'
  local cpu_model='unknown'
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
    Darwin) cpu_model=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || printf 'unknown') ;;
    Linux) cpu_model=$(awk -F: '/^model name|^Hardware/{gsub(/^[ \t]+/, "", $2); print $2; exit}' /proc/cpuinfo 2>/dev/null || printf 'unknown') ;;
    *) ;;
  esac

  local native_case_count=0
  native_case_count=$(grep -c $'^case\t' "$native_list" || printf '0')

  local report_path="$run_dir/comparison-report.json"
  # shellcheck disable=SC2016 # jq variables are intentional.
  "$jq_bin" -s \
    --slurpfile build_rounds "$build_rounds_jsonl" \
    --arg schema 'frost-criterion-pilot-report/v1' \
    --arg observed_at "$utc_now" \
    --arg git_sha "$git_sha" \
    --arg git_dirty "$git_dirty" \
    --arg root_lock_sha "$root_lock_after" \
    --arg pilot_lock_sha "$pilot_lock_sha" \
    --arg rustc_verbose "$rustc_ver" \
    --arg cargo_version "$cargo_ver" \
    --arg os "$os_info" \
    --arg cpu_model "$cpu_model" \
    --arg case_name "$PILOT_CASE" \
    --argjson expected_answer 21846 \
    --arg list_parity 'verified' \
    --arg catalog_inventory_status "$catalog_inventory_status" \
    --argjson rounds_count "$rounds" \
    --argjson pilot_cold_s "$pilot_cold_s" \
    --argjson pilot_warm_s "$pilot_warm_s" \
    --argjson native_cold_s "$native_cold_s" \
    --argjson native_warm_s "$native_warm_s" \
    --argjson pilot_bin_bytes "$pilot_bin_bytes" \
    --argjson native_bin_bytes "$native_bin_bytes" \
    --argjson native_case_count "$native_case_count" \
    --arg samples_csv_sha "$(sha256_file "$samples_csv")" \
    --arg last_native_row "$native_row_csv" \
    '
      def med(arr):
        (arr | sort) as $s |
        ($s | length) as $n |
        if $n == 0 then null
        elif ($n % 2) == 1 then $s[($n - 1) / 2]
        else ($s[$n / 2 - 1] + $s[$n / 2]) / 2 end;
      . as $rounds |
      ($rounds | map(.native.median_ns)) as $nat_meds |
      ($rounds | map(.criterion.sample_median_ns)) as $crit_meds |
      ($rounds | map(.paired_diff_ns)) as $diffs |
      {
        schema: $schema,
        observed_at: $observed_at,
        source_revision: $git_sha,
        source_dirty: $git_dirty,
        root_cargo_lock_sha256: $root_lock_sha,
        pilot_cargo_lock_sha256: $pilot_lock_sha,
        host: {
          os: $os,
          cpu_model: $cpu_model,
          rustc_verbose: $rustc_verbose,
          cargo_version: $cargo_version
        },
        matched_kernel: {
          case: $case_name,
          shared_source: "crates/frost-stored/benches/support/ordered_set_pilot.rs",
          exact_btree_oracle: $expected_answer
        },
        inventory_parity: {
          frost_list_matches_criterion_terse: $list_parity,
          catalog_inventory: $catalog_inventory_status
        },
        build_overhead: {
          cold_rounds: ($build_rounds | length),
          pilot_cold_seconds: $pilot_cold_s,
          pilot_warm_seconds: $pilot_warm_s,
          native_cold_seconds: $native_cold_s,
          native_warm_seconds: $native_warm_s,
          build_rounds: $build_rounds,
          pilot_binary_bytes: $pilot_bin_bytes,
          native_binary_bytes: $native_bin_bytes,
          pilot_binary_case_count: 1,
          native_binary_case_count: $native_case_count,
          binary_size_note: "pilot binary contains 1 benchmark case while native ordered_sets binary contains all listed ordered_sets cases"
        },
        summary: {
          rounds: $rounds_count,
          native_round_median_ns: med($nat_meds),
          native_round_min_ns: ($nat_meds | min),
          native_round_max_ns: ($nat_meds | max),
          criterion_round_median_ns: med($crit_meds),
          criterion_round_min_ns: ($crit_meds | min),
          criterion_round_max_ns: ($crit_meds | max),
          paired_diff_median_ns: med($diffs),
          samples_csv_sha256: $samples_csv_sha,
          sample_native_row: $last_native_row
        },
        rounds: $rounds,
        recommendation_kind: "fixed_maintainer_disposition",
        recommendation: "keep_native_default_pending_review"
      }
    ' "$rounds_jsonl" >"$report_path"

  printf 'criterion pilot complete (%d paired rounds)\n' "$rounds"
  printf 'report: %s\n' "$report_path"
  printf 'samples: %s\n' "$samples_csv"
}

main "$@"
