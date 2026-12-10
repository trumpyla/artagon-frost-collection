#!/usr/bin/env bash
# Paired BAAB (before -> after -> after -> before) frozen-binary benchmark comparison
# runner using the shared kernel-flock quiet-host lock and the unified TSV schema.
# Compatible with Bash 3.2+ and 5.x (no eval, mapfile, or associative arrays).
set -euo pipefail
export LC_ALL=C

readonly FILTER_RE='^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$'
readonly CSV_HEADER='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'
readonly TSV_HEADER=$'iter\thyp_id\tbead_id\tbase_sha\tcand_sha\tdecision\tbench_target\tprimary_case\trounds\taa_noise_pct\tbefore_ns\tafter_ns\tspeedup_ratio\tallocs_before_after\tbytes_before_after\tworst_guardrail_and_delta\tnotes'

usage() {
  printf 'usage: %s --before-bin PATH --after-bin PATH --primary-case NAME --control-case NAME [options]\n' "$0" >&2
  exit 2
}

sha256_file() {
  local path=$1
  local out=''
  if [[ ! -f $path ]]; then
    printf 'unavailable'
    return 0
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    out=$(sha256sum "$path")
    printf '%s' "${out%% *}"
  elif command -v shasum >/dev/null 2>&1; then
    out=$(shasum -a 256 "$path")
    printf '%s' "${out%% *}"
  else
    printf 'unavailable'
  fi
}

script_dir=$(cd "$(dirname "$0")" && pwd -P)
jq_bin=${JQ:-jq}
rustc_bin=${RUSTC:-rustc}
bash_bin=${FROST_TEST_BASH:-${BASH:-bash}}
lock_script="$script_dir/bench-lock.sh"
selector_script="$script_dir/bench-selector.sh"

before_bin=''
after_bin=''
primary_case=''
control_case=''
bench_filter=''
bench_tags=''
bench_scaling=''
rounds=2
aa_noise_pct='3.0'
out_dir=''
tsv_path=''
iter_id='0'
hyp_id='UNSET'
bead_id='UNSET'
base_sha='unknown'
cand_sha=''
source_dirty='unknown'
rustc_version=''
before_arm_patched='false'
after_arm_patched='false'
variant_note=''
aa_receipt=''
aa_receipt_label=''
bench_target='unknown'
allocs_ba='0/0'
bytes_ba='0/0'
cli_allocs_set=0
cli_bytes_set=0
alloc_json_before=''
alloc_json_after=''
alloc_case=''
notes=''
use_lock=1
roster_file=''
inventory_sidecar=''
tags_sidecar=''
target_src=''
no_guardrails=0
guardrail_cases=()

while (($# > 0)); do
  case $1 in
    --before-bin)
      (($# >= 2)) || usage
      before_bin=$2
      shift 2
      ;;
    --after-bin)
      (($# >= 2)) || usage
      after_bin=$2
      shift 2
      ;;
    --primary-case)
      (($# >= 2)) || usage
      primary_case=$2
      shift 2
      ;;
    --control-case | --control)
      (($# >= 2)) || usage
      control_case=$2
      shift 2
      ;;
    --guardrail)
      (($# >= 2)) || usage
      guardrail_cases+=("$2")
      shift 2
      ;;
    --roster-file)
      (($# >= 2)) || usage
      roster_file=$2
      shift 2
      ;;
    --inventory-sidecar)
      (($# >= 2)) || usage
      inventory_sidecar=$2
      shift 2
      ;;
    --tags-sidecar)
      (($# >= 2)) || usage
      tags_sidecar=$2
      shift 2
      ;;
    --target-src)
      (($# >= 2)) || usage
      target_src=$2
      shift 2
      ;;
    --no-guardrails)
      no_guardrails=1
      shift
      ;;
    --source-dirty)
      (($# >= 2)) || usage
      source_dirty=$2
      shift 2
      ;;
    --rustc)
      (($# >= 2)) || usage
      rustc_version=$2
      shift 2
      ;;
    --before-patched)
      (($# >= 2)) || usage
      before_arm_patched=$2
      shift 2
      ;;
    --after-patched)
      (($# >= 2)) || usage
      after_arm_patched=$2
      shift 2
      ;;
    --variant-note)
      (($# >= 2)) || usage
      variant_note=$2
      shift 2
      ;;
    --aa-receipt)
      (($# >= 2)) || usage
      aa_receipt=$2
      shift 2
      ;;
    --aa-receipt-label)
      (($# >= 2)) || usage
      aa_receipt_label=$2
      shift 2
      ;;
    --filter)
      (($# >= 2)) || usage
      bench_filter=$2
      shift 2
      ;;
    --tags)
      (($# >= 2)) || usage
      bench_tags=$2
      shift 2
      ;;
    --scaling)
      (($# >= 2)) || usage
      bench_scaling=$2
      shift 2
      ;;
    --rounds)
      (($# >= 2)) || usage
      rounds=$2
      shift 2
      ;;
    --aa-noise-pct)
      (($# >= 2)) || usage
      aa_noise_pct=$2
      shift 2
      ;;
    --out-dir)
      (($# >= 2)) || usage
      out_dir=$2
      shift 2
      ;;
    --tsv)
      (($# >= 2)) || usage
      tsv_path=$2
      shift 2
      ;;
    --iter)
      (($# >= 2)) || usage
      iter_id=$2
      shift 2
      ;;
    --hyp-id)
      (($# >= 2)) || usage
      hyp_id=$2
      shift 2
      ;;
    --bead-id)
      (($# >= 2)) || usage
      bead_id=$2
      shift 2
      ;;
    --base-sha)
      (($# >= 2)) || usage
      base_sha=$2
      shift 2
      ;;
    --cand-sha)
      (($# >= 2)) || usage
      cand_sha=$2
      shift 2
      ;;
    --bench-target)
      (($# >= 2)) || usage
      bench_target=$2
      shift 2
      ;;
    --allocs-before-after)
      (($# >= 2)) || usage
      allocs_ba=$2
      cli_allocs_set=1
      shift 2
      ;;
    --bytes-before-after)
      (($# >= 2)) || usage
      bytes_ba=$2
      cli_bytes_set=1
      shift 2
      ;;
    --alloc-json-before)
      (($# >= 2)) || usage
      alloc_json_before=$2
      shift 2
      ;;
    --alloc-json-after)
      (($# >= 2)) || usage
      alloc_json_after=$2
      shift 2
      ;;
    --alloc-case)
      (($# >= 2)) || usage
      alloc_case=$2
      shift 2
      ;;
    --notes)
      (($# >= 2)) || usage
      notes=$2
      shift 2
      ;;
    --no-lock)
      use_lock=0
      shift
      ;;
    -h | --help)
      usage
      ;;
    *)
      printf 'error: unknown option: %s\n' "$1" >&2
      usage
      ;;
  esac
done

if [[ -z $before_bin || -z $after_bin || -z $primary_case ]]; then
  usage
fi
if [[ -z $control_case ]]; then
  printf 'error: --control-case is required for a qualifying BAAB decision\n' >&2
  exit 2
fi
if [[ $control_case == "$primary_case" ]]; then
  printf 'error: --control-case must differ from --primary-case: %q\n' "$control_case" >&2
  exit 2
fi
if [[ ! -x $before_bin ]]; then
  printf 'error: --before-bin is not executable: %s\n' "$before_bin" >&2
  exit 2
fi
if [[ ! -x $after_bin ]]; then
  printf 'error: --after-bin is not executable: %s\n' "$after_bin" >&2
  exit 2
fi
if [[ ! $rounds =~ ^[1-9][0-9]*$ ]]; then
  printf 'error: --rounds must be a positive integer: %q\n' "$rounds" >&2
  exit 2
fi
if [[ ! $aa_noise_pct =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
  printf 'error: --aa-noise-pct must be a non-negative number: %q\n' "$aa_noise_pct" >&2
  exit 2
fi
if [[ -n $bench_filter && ! $bench_filter =~ $FILTER_RE ]]; then
  printf 'error: invalid --filter: %q\n' "$bench_filter" >&2
  exit 2
fi
if [[ -n $bench_tags && ! $bench_tags =~ $FILTER_RE ]]; then
  printf 'error: invalid --tags: %q\n' "$bench_tags" >&2
  exit 2
fi
if [[ -n $bench_scaling && $bench_scaling != 0 && $bench_scaling != 1 ]]; then
  printf 'error: --scaling must be 0 or 1: %q\n' "$bench_scaling" >&2
  exit 2
fi
if [[ $source_dirty != unknown && $source_dirty != true && $source_dirty != false ]]; then
  printf 'error: --source-dirty must be true, false, or unknown: %q\n' "$source_dirty" >&2
  exit 2
fi
if [[ $before_arm_patched != true && $before_arm_patched != false ]]; then
  printf 'error: --before-patched must be true or false: %q\n' "$before_arm_patched" >&2
  exit 2
fi
if [[ $after_arm_patched != true && $after_arm_patched != false ]]; then
  printf 'error: --after-patched must be true or false: %q\n' "$after_arm_patched" >&2
  exit 2
fi
if [[ -z $rustc_version ]]; then
  if command -v "$rustc_bin" >/dev/null 2>&1; then
    rustc_version=$("$rustc_bin" -vV 2>/dev/null | sed -n '1p' | tr -d '\r' || true)
  fi
  if [[ -z $rustc_version ]]; then
    rustc_version='rustc unknown'
  fi
fi
if [[ -n $roster_file && ! -f $roster_file ]]; then
  printf 'error: --roster-file not found: %s\n' "$roster_file" >&2
  exit 2
fi
if [[ -n $inventory_sidecar ]]; then
  if [[ ! -f $inventory_sidecar ]]; then
    printf 'error: --inventory-sidecar not found: %s\n' "$inventory_sidecar" >&2
    exit 2
  fi
  if [[ -z $target_src ]]; then
    printf 'error: --inventory-sidecar requires --target-src\n' >&2
    exit 2
  fi
fi
if [[ -n $tags_sidecar && ! -f $tags_sidecar ]]; then
  printf 'error: --tags-sidecar not found: %s\n' "$tags_sidecar" >&2
  exit 2
fi
if [[ -n $aa_receipt && ! -f $aa_receipt ]]; then
  printf 'error: --aa-receipt not found: %s\n' "$aa_receipt" >&2
  exit 2
fi
if [[ -n $alloc_json_before && -z $alloc_json_after ]] || [[ -z $alloc_json_before && -n $alloc_json_after ]]; then
  printf 'error: --alloc-json-before and --alloc-json-after must be provided together\n' >&2
  exit 2
fi
if [[ $allocs_ba != NA && ! $allocs_ba =~ ^[0-9]+/[0-9]+$ ]]; then
  printf 'error: invalid --allocs-before-after (expected N/M or NA): %q\n' "$allocs_ba" >&2
  exit 2
fi
if [[ $bytes_ba != NA && ! $bytes_ba =~ ^[0-9]+/[0-9]+$ ]]; then
  printf 'error: invalid --bytes-before-after (expected N/M or NA): %q\n' "$bytes_ba" >&2
  exit 2
fi

extract_alloc_pair_from_json() {
  local before_json=$1
  local after_json=$2
  local target_case=$3
  local extracted=''

  if [[ ! -f $before_json ]]; then
    printf 'error: --alloc-json-before not found: %s\n' "$before_json" >&2
    exit 2
  fi
  if [[ ! -f $after_json ]]; then
    printf 'error: --alloc-json-after not found: %s\n' "$after_json" >&2
    exit 2
  fi
  # shellcheck disable=SC2016
  if ! extracted=$("$jq_bin" -n -r \
    --arg target "$target_case" \
    --slurpfile b "$before_json" \
    --slurpfile a "$after_json" '
    def cases_of($doc):
      if ($doc | type) == "object" and (($doc.cases | type) == "array") then $doc.cases
      elif ($doc | type) == "array" then $doc
      else error("expected alloc JSON with cases array") end;
    def pick_case($items; $want):
      if $want != "" then
        ([$items[] | select((.case // .name) == $want)]) as $m |
        if ($m | length) == 1 then $m[0]
        else error("alloc case \($want) missing or ambiguous in alloc JSON") end
      elif ($items | length) == 1 then
        $items[0]
      else
        error("alloc JSON contains multiple cases; pass --alloc-case")
      end;
    def req_uint($v; $lbl):
      if ($v | type) == "number" and ($v >= 0) and (($v | floor) == $v) then ($v | floor)
      else error("invalid \($lbl) value in alloc JSON") end;
    (cases_of($b[0])) as $bcases |
    (cases_of($a[0])) as $acases |
    (pick_case($bcases; $target)) as $bo |
    (pick_case($acases; ($bo.case // $bo.name // $target))) as $ao |
    (req_uint(($bo.allocs // $bo.allocations); "before allocs")) as $ba |
    (req_uint(($ao.allocs // $ao.allocations); "after allocs")) as $aa |
    (req_uint(($bo.bytes // $bo.bytes_allocated); "before bytes")) as $bb |
    (req_uint(($ao.bytes // $ao.bytes_allocated); "after bytes")) as $ab |
    "\($ba)/\($aa)\t\($bb)/\($ab)"
  '); then
    printf 'error: failed to extract verified allocation counts from %s and %s\n' \
      "$before_json" "$after_json" >&2
    exit 2
  fi
  allocs_ba=${extracted%%$'\t'*}
  bytes_ba=${extracted#*$'\t'}
}

alloc_evidence='none'
if [[ -n $alloc_json_before ]]; then
  extract_alloc_pair_from_json "$alloc_json_before" "$alloc_json_after" "$alloc_case"
  alloc_evidence='verified_json'
elif ((cli_allocs_set == 1 || cli_bytes_set == 1)); then
  alloc_evidence='unverified_cli'
fi

if [[ -z $out_dir ]]; then
  mkdir -p target/bench-baab
  out_dir=$(mktemp -d "target/bench-baab/baab-$(date -u '+%Y%m%dT%H%M%SZ').XXXXXXXX")
else
  mkdir -p "$out_dir"
fi

run_one_arm() {
  local bin=$1
  local out_csv=$2
  local err_log=$3
  (
    unset FROST_BENCH_LIST FROST_BENCH_QUICK FROST_BENCH_FILTER FROST_BENCH_TAGS FROST_BENCH_SCALING
    if [[ -n $bench_filter ]]; then
      export FROST_BENCH_FILTER="$bench_filter"
    fi
    if [[ -n $bench_tags ]]; then
      export FROST_BENCH_TAGS="$bench_tags"
    fi
    if [[ $bench_scaling == 1 ]]; then
      export FROST_BENCH_SCALING=1
    fi
    "$bin"
  ) >"$out_csv" 2>"$err_log"
}

validate_and_extract_csv() {
  local path=$1
  local arm=$2
  local pair_idx=$3
  local out_jsonl=$4
  local parsed=''

  if [[ ! -s $path ]]; then
    printf 'error: empty benchmark CSV: %s\n' "$path" >&2
    return 1
  fi

  # Strict 12-column schema, positive timing validation, and per-file duplicate rejection.
  # shellcheck disable=SC2016
  if ! parsed=$("$jq_bin" -Rs \
    --arg expected_hdr "$CSV_HEADER" \
    --arg arm "$arm" \
    --argjson pair "$pair_idx" \
    --arg csv_path "$path" '
    (split("\n") | map(gsub("\r$"; "")) | map(select(length > 0))) as $lines |
    if ($lines | length) == 0 then
      error("empty benchmark CSV: \($csv_path)")
    elif any($lines[]; startswith("#")) then
      error("non-publishable or comment line in BAAB CSV: \($csv_path)")
    elif $lines[0] != $expected_hdr then
      error("unexpected CSV header in \($csv_path): \($lines[0])")
    elif ($lines | length) < 2 then
      error("zero timed rows in BAAB CSV: \($csv_path)")
    else
      ($lines[1:] | map(
        . as $raw |
        ($raw | split(",")) as $cols |
        if ($cols | length) != 12 then
          error("malformed 12-column row in \($csv_path) (got \($cols | length) cols): \($raw)")
        elif ($cols[0] | test("^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$") | not) then
          error("invalid case name in \($csv_path): \($cols[0])")
        elif ($cols[1] | test("^[1-9][0-9]*$") | not) then
          error("invalid iterations in \($csv_path) for \($cols[0]): \($cols[1])")
        elif any($cols[2:][]; (test("^[0-9]+(\\.[0-9]+)?$") | not)) then
          error("invalid numeric timing field in \($csv_path) for \($cols[0])")
        elif (($cols[2] | tonumber) <= 0) or (($cols[3] | tonumber) < 0) or (($cols[4] | tonumber) <= 0) then
          error("non-positive timing in \($csv_path) for \($cols[0])")
        else
          {pair: $pair, arm: $arm, case_name: $cols[0], median_ns: ($cols[2] | tonumber)}
        end
      )) as $rows |
      ($rows | map(.case_name)) as $names |
      if ($names | length) != ($names | unique | length) then
        error("duplicate case name in BAAB CSV: \($csv_path)")
      else
        $rows[]
      end
    end
  ' -c "$path"); then
    printf 'error: invalid BAAB CSV %s\n' "$path" >&2
    return 1
  fi
  printf '%s\n' "$parsed" >>"$out_jsonl"
  return 0
}

run_baab_sequence() {
  local records_jsonl=$1
  local r=1
  local step=0
  local arm=''
  local bin=''
  local csv=''
  local err=''
  local pair_idx=0
  : >"$records_jsonl"
  for ((r = 1; r <= rounds; r++)); do
    step=0
    for arm in before after after before; do
      step=$((step + 1))
      if ((step <= 2)); then
        pair_idx=$(((r - 1) * 2 + 1))
      else
        pair_idx=$(((r - 1) * 2 + 2))
      fi
      if [[ $arm == before ]]; then
        bin=$before_bin
      else
        bin=$after_bin
      fi
      csv="$out_dir/r${r}_s${step}_p${pair_idx}_${arm}.csv"
      err="$out_dir/r${r}_s${step}_p${pair_idx}_${arm}.stderr"
      if ! run_one_arm "$bin" "$csv" "$err"; then
        cat "$err" >&2
        printf 'error: %s binary failed at round %d step %d\n' "$arm" "$r" "$step" >&2
        exit 1
      fi
      if ! validate_and_extract_csv "$csv" "$arm" "$pair_idx" "$records_jsonl"; then
        exit 1
      fi
    done
  done
}

# Acquire quiet-host lock for the entire BAAB sequence so no concurrent runs overlap.
if ((use_lock == 1)); then
  reexec_args=(
    --no-lock
    --before-bin "$before_bin"
    --after-bin "$after_bin"
    --primary-case "$primary_case"
    --control-case "$control_case"
    --rounds "$rounds"
    --aa-noise-pct "$aa_noise_pct"
    --out-dir "$out_dir"
    --iter "$iter_id"
    --hyp-id "$hyp_id"
    --bead-id "$bead_id"
    --base-sha "$base_sha"
    --bench-target "$bench_target"
  )
  if [[ -n $bench_filter ]]; then
    reexec_args+=(--filter "$bench_filter")
  fi
  if [[ -n $bench_tags ]]; then
    reexec_args+=(--tags "$bench_tags")
  fi
  if [[ -n $bench_scaling ]]; then
    reexec_args+=(--scaling "$bench_scaling")
  fi
  if [[ -n $tsv_path ]]; then
    reexec_args+=(--tsv "$tsv_path")
  fi
  if [[ -n $cand_sha ]]; then
    reexec_args+=(--cand-sha "$cand_sha")
  fi
  if [[ -n $alloc_json_before ]]; then
    reexec_args+=(--alloc-json-before "$alloc_json_before" --alloc-json-after "$alloc_json_after")
    if [[ -n $alloc_case ]]; then
      reexec_args+=(--alloc-case "$alloc_case")
    fi
  else
    if ((cli_allocs_set == 1)); then
      reexec_args+=(--allocs-before-after "$allocs_ba")
    fi
    if ((cli_bytes_set == 1)); then
      reexec_args+=(--bytes-before-after "$bytes_ba")
    fi
  fi
  if [[ -n $notes ]]; then
    reexec_args+=(--notes "$notes")
  fi
  if [[ -n $roster_file ]]; then
    reexec_args+=(--roster-file "$roster_file")
  fi
  if [[ -n $inventory_sidecar ]]; then
    reexec_args+=(--inventory-sidecar "$inventory_sidecar" --target-src "$target_src")
  fi
  if [[ -n $tags_sidecar ]]; then
    reexec_args+=(--tags-sidecar "$tags_sidecar")
  fi
  if ((no_guardrails == 1)); then
    reexec_args+=(--no-guardrails)
  fi
  if [[ $source_dirty != unknown ]]; then
    reexec_args+=(--source-dirty "$source_dirty")
  fi
  reexec_args+=(--rustc "$rustc_version" --before-patched "$before_arm_patched" --after-patched "$after_arm_patched")
  if [[ -n $variant_note ]]; then
    reexec_args+=(--variant-note "$variant_note")
  fi
  if [[ -n $aa_receipt ]]; then
    reexec_args+=(--aa-receipt "$aa_receipt")
  fi
  if [[ -n $aa_receipt_label ]]; then
    reexec_args+=(--aa-receipt-label "$aa_receipt_label")
  fi
  if ((${#guardrail_cases[@]} > 0)); then
    for g in "${guardrail_cases[@]}"; do
      reexec_args+=(--guardrail "$g")
    done
  fi

  "$bash_bin" "$lock_script" -- "$bash_bin" "$0" "${reexec_args[@]}"
  exit $?
fi

# Verify --aa-receipt (when provided) BEFORE timing: snapshot the file once,
# require a valid 64-hex SHA-256 digest over those exact bytes, verify identical
# binaries, positive integer rounds, exact unique pair IDs 1..(2*rounds) in both
# primary and control arrays, positive medians, formula-consistent drifts, exact
# control identity, and the documented threshold rule.
aa_verified_json='null'
aa_snapshot=''
cleanup_aa_snapshot() {
  if [[ -n ${aa_snapshot:-} ]]; then
    rm -f "$aa_snapshot"
    aa_snapshot=''
  fi
}
effective_aa_label=$aa_receipt_label
if [[ -z $effective_aa_label ]]; then
  effective_aa_label=$aa_receipt
fi
if [[ -n $aa_receipt ]]; then
  trap 'cleanup_aa_snapshot' EXIT
  trap 'cleanup_aa_snapshot; trap - INT; kill -INT $$' INT
  trap 'cleanup_aa_snapshot; trap - TERM; kill -TERM $$' TERM
  trap 'cleanup_aa_snapshot; trap - HUP; kill -HUP $$' HUP
  aa_snapshot=$(mktemp "${out_dir}/.aa-receipt.verified.XXXXXX")
  cat -- "$aa_receipt" >"$aa_snapshot"
  aa_receipt_sha256=$(sha256_file "$aa_snapshot")
  if [[ ! $aa_receipt_sha256 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'error: --aa-receipt requires a verified 64-hex SHA-256 digest (got: %q)\n' "$aa_receipt_sha256" >&2
    exit 2
  fi
  # shellcheck disable=SC2016
  if ! aa_verified_json=$("$jq_bin" -sc \
    --arg want_control "$control_case" \
    --arg aa_label "$effective_aa_label" \
    --arg aa_sha "$aa_receipt_sha256" \
    --argjson declared_band "$aa_noise_pct" '
    def round2: ((. * 100 | round) / 100);
    def ceil_tenth: (((. * 10) | ceil) / 10);
    def drift_consistent:
      ([1e-9, (.before_ns - 0.0005)] | max) as $b_lo |
      (.before_ns + 0.0005) as $b_hi |
      ([0.0, (.after_ns - 0.0005)] | max) as $a_lo |
      (.after_ns + 0.0005) as $a_hi |
      (if $a_lo > $b_hi then (($a_lo - $b_hi) / $b_hi) * 100.0
       elif $a_hi < $b_lo then (($b_lo - $a_hi) / $b_lo) * 100.0
       else 0.0 end) as $min_d |
      ([((($a_hi - $b_lo) | fabs) / $b_lo) * 100.0,
        ((($b_hi - $a_lo) | fabs) / $b_hi) * 100.0] | max) as $max_d |
      (.drift_pct >= ($min_d - 0.01)) and (.drift_pct <= ($max_d + 0.01));
    def valid_pair_array($arr; $want_len; $label):
      if ($arr | type) != "array" then
        error("A/A receipt \($label) must be an array")
      elif ($arr | length) != $want_len then
        error("A/A receipt \($label) length (\($arr | length)) does not match 2 * rounds (\($want_len))")
      elif ([$arr[] | .pair] | all(type == "number" and (. == floor)) | not) then
        error("A/A receipt \($label) contains non-integer pair IDs")
      elif ([$arr[] | .pair] | sort | to_entries | all(.value == (.key + 1)) | not) then
        error("A/A receipt \($label) pair IDs must be unique 1..\($want_len)")
      elif any($arr[];
        ((.before_ns | type) != "number") or (.before_ns <= 0)
        or ((.after_ns | type) != "number") or (.after_ns <= 0)
        or ((.drift_pct | type) != "number") or (.drift_pct < 0)
        or (drift_consistent | not)
      ) then
        error("A/A receipt \($label) contains non-positive medians or inconsistent drift_pct")
      else
        true
      end;
    if length != 1 then
      error("A/A receipt must contain exactly one JSON document")
    elif ($aa_sha | test("^[0-9a-f]{64}$") | not) then
      error("A/A receipt SHA-256 must be 64 lowercase hex characters")
    else
      .[0] |
      if (type != "object") or (.schema != "frost-bench-baab/v1") then
        error("A/A receipt must have schema frost-bench-baab/v1")
      elif (.before_bin_sha256 | type) != "string" or (.before_bin_sha256 | test("^[0-9a-f]{64}$") | not)
           or (.after_bin_sha256 | type) != "string" or (.before_bin_sha256 != .after_bin_sha256) then
        error("A/A receipt must compare identical executables (matching 64-hex before/after binary SHA-256)")
      elif .roster_complete != true then
        error("A/A receipt must have roster_complete == true")
      elif (.rounds | type) != "number" or (.rounds < 1) or ((.rounds | floor) != .rounds) then
        error("A/A receipt must declare a positive integer rounds count")
      elif .control_case != $want_control then
        error("A/A receipt control_case (\(.control_case)) does not match --control-case (\($want_control))")
      else
        (.rounds * 2) as $want_len |
        if valid_pair_array(.primary_pairs; $want_len; "primary_pairs")
           and valid_pair_array(.control_stability.pair_drifts; $want_len; "control_stability.pair_drifts") then
          ([.primary_pairs[] | .drift_pct] | max | round2) as $p_max |
          ([.control_stability.pair_drifts[] | .drift_pct] | max | round2) as $c_max |
          ([$p_max, $c_max] | max) as $obs_max |
          ($obs_max | ceil_tenth) as $min_band |
          if $declared_band < $min_band then
            error("declared --aa-noise-pct (\($declared_band)) is below A/A derived minimum band \($min_band) (primary_max=\($p_max), control_max=\($c_max))")
          else
            {
              verified: true,
              aa_receipt: $aa_label,
              aa_receipt_sha256: $aa_sha,
              aa_control_case: .control_case,
              aa_control_case_match: true,
              aa_primary_max_pair_drift_pct: $p_max,
              aa_control_max_pair_drift_pct: $c_max,
              derived_min_band_pct: $min_band
            }
          end
        else
          error("invalid A/A pair arrays")
        end
      end
    end
  ' "$aa_snapshot"); then
    printf 'error: --aa-receipt validation failed for %s\n' "$aa_receipt" >&2
    exit 2
  fi
  cleanup_aa_snapshot
  trap - EXIT INT TERM HUP
fi

# Freeze the expected pre-timing roster BEFORE running any timed arm so a
# guardrail (including non-designated control-like rows) omitted from BOTH arms
# can never vanish silently into KEEP, and selectors match the timed arms.
explicit_guardrails_json='[]'
if ((${#guardrail_cases[@]} > 0)); then
  explicit_guardrails_json=$(printf '%s\n' "${guardrail_cases[@]}" | "$jq_bin" -R . | "$jq_bin" -sc 'unique')
fi

frozen_roster_json='[]'
roster_source=''
if [[ -n $roster_file ]]; then
  roster_source='roster_file'
  # Accept either a JSON array of case strings or newline-delimited case IDs.
  if ! frozen_roster_json=$("$jq_bin" -sce 'if length == 1 and (.[0] | type) == "array" and all(.[0][]; type == "string" and length > 0) then (.[0] | unique) else error("expected string array") end' "$roster_file" 2>/dev/null); then
    # shellcheck disable=SC2016
    frozen_roster_json=$("$jq_bin" -Rsc 'split("\n") | map(gsub("\r$"; "") | gsub("^\\s+|\\s+$"; "")) | map(select(length > 0 and (startswith("#") | not))) | unique' "$roster_file")
  fi
  if [[ $(printf '%s\n' "$frozen_roster_json" | "$jq_bin" 'length') -eq 0 ]]; then
    printf 'error: --roster-file %s resolved zero case IDs\n' "$roster_file" >&2
    exit 2
  fi
elif [[ -n $inventory_sidecar ]]; then
  roster_source='inventory_sidecar'
  if [[ ! -f $selector_script ]]; then
    printf 'error: missing shared benchmark selector helper: %s\n' "$selector_script" >&2
    exit 2
  fi
  sel_args=(
    select-sidecar
    --inv-sidecar "$inventory_sidecar"
    --target "$target_src"
    --filter "$bench_filter"
    --tags "$bench_tags"
    --scaling "${bench_scaling:-0}"
  )
  if [[ -n $tags_sidecar ]]; then
    sel_args+=(--tags-sidecar "$tags_sidecar")
  fi
  if sel_container=$(JQ="$jq_bin" "$bash_bin" "$selector_script" "${sel_args[@]}"); then
    frozen_roster_json=$(printf '%s\n' "$sel_container" | "$jq_bin" -ec 'if .status == "ok" and (.cases | type) == "array" then .cases else error("invalid selector container") end')
  else
    sel_rc=$?
    exit "$sel_rc"
  fi
  if [[ $(printf '%s\n' "$frozen_roster_json" | "$jq_bin" 'length') -eq 0 ]]; then
    printf 'error: --inventory-sidecar matched zero cases for %s (filter=%q tags=%q)\n' \
      "$target_src" "$bench_filter" "$bench_tags" >&2
    exit 2
  fi
elif ((${#guardrail_cases[@]} > 0)); then
  roster_source='explicit_guardrails'
elif ((no_guardrails == 1)); then
  roster_source='explicit_no_guardrails'
else
  # Preflight `FROST_BENCH_LIST=1 FROST_BENCH_LIST_META=1` on `--before-bin`
  # before timing, filtered with the shared selector (name + tags + scaling + LLC).
  if [[ ! -f $selector_script ]]; then
    printf 'error: missing shared benchmark selector helper: %s\n' "$selector_script" >&2
    exit 2
  fi
  preflight_list="$out_dir/preflight.list"
  preflight_err="$out_dir/preflight.stderr"
  if (
    unset FROST_BENCH_QUICK FROST_BENCH_FILTER FROST_BENCH_TAGS FROST_BENCH_SCALING
    export FROST_BENCH_LIST=1
    export FROST_BENCH_LIST_META=1
    "$before_bin"
  ) >"$preflight_list" 2>"$preflight_err"; then
    if sel_container=$(JQ="$jq_bin" "$bash_bin" "$selector_script" select-listing \
      --file "$preflight_list" \
      --filter "$bench_filter" \
      --tags "$bench_tags" \
      --scaling "${bench_scaling:-0}"); then
      frozen_roster_json=$(printf '%s\n' "$sel_container" | "$jq_bin" -ec 'if .status == "ok" and (.cases | type) == "array" then .cases else error("invalid selector container") end')
      if [[ $(printf '%s\n' "$frozen_roster_json" | "$jq_bin" 'length') -gt 0 ]]; then
        roster_source='before_bin_preflight'
      fi
    else
      sel_rc=$?
      exit "$sel_rc"
    fi
  fi
fi

if [[ -z $roster_source ]]; then
  printf 'error: pre-timing guardrail roster required; pass --roster-file, --inventory-sidecar + --target-src, --guardrail, --no-guardrails, or use a FROST_BENCH_LIST-capable binary\n' >&2
  exit 2
fi

before_bin_sha256=$(sha256_file "$before_bin")
after_bin_sha256=$(sha256_file "$after_bin")

records_jsonl="$out_dir/records.jsonl"
run_baab_sequence "$records_jsonl"

effective_cand_sha_meta=$cand_sha
if [[ -z $effective_cand_sha_meta ]]; then
  effective_cand_sha_meta='none'
fi

summary_json="$out_dir/baab-summary.json"
# shellcheck disable=SC2016
"$jq_bin" -s \
  --arg primary "$primary_case" \
  --arg control "$control_case" \
  --arg base_sha "$base_sha" \
  --arg cand_sha "$effective_cand_sha_meta" \
  --arg source_dirty "$source_dirty" \
  --arg rustc_version "$rustc_version" \
  --argjson before_arm_patched "$before_arm_patched" \
  --argjson after_arm_patched "$after_arm_patched" \
  --arg before_bin_sha "$before_bin_sha256" \
  --arg after_bin_sha "$after_bin_sha256" \
  --arg variant_note "$variant_note" \
  --arg aa_receipt "$effective_aa_label" \
  --argjson aa_verified "$aa_verified_json" \
  --arg roster_source "$roster_source" \
  --argjson rounds "$rounds" \
  --argjson aa_noise "$aa_noise_pct" \
  --arg allocs_ba "$allocs_ba" \
  --arg bytes_ba "$bytes_ba" \
  --arg alloc_evidence "$alloc_evidence" \
  --argjson explicit_guardrails "$explicit_guardrails_json" \
  --argjson frozen_roster "$frozen_roster_json" \
  '
  def median:
    sort |
    if length == 0 then null
    elif (length % 2) == 1 then .[(length / 2 | floor)]
    else (.[(length / 2) - 1] + .[(length / 2)]) / 2
    end;
  def round2: ((. * 100 | round) / 100);
  def round3: ((. * 1000 | round) / 1000);
  def round4: ((. * 10000 | round) / 10000);
  def ceil_tenth: (((. * 10) | ceil) / 10);
  def pct_drop($spec):
    ($spec | split("/")) as $p |
    if ($p | length) == 2 and ($p[0] | test("^[0-9]+$")) and ($p[1] | test("^[0-9]+$")) and (($p[0] | tonumber) > 0) then
      ((($p[0] | tonumber) - ($p[1] | tonumber)) / ($p[0] | tonumber)) * 100.0
    else 0.0 end;

  . as $rows |
  [range(1; ($rounds * 2) + 1)] as $expected_pairs |
  # Preserve EVERY non-primary, non-designated-control entry from the pre-timing
  # roster (never drop control-like rows, never add post-timing discoveries).
  (
    $frozen_roster | map(select(. != $primary and . != $control))
  ) as $frozen_guardrails |
  (($explicit_guardrails + $frozen_guardrails) | map(select(. != $primary and . != $control)) | unique) as $expected_guardrails |
  (([$primary, $control] + $expected_guardrails) | unique) as $expected_cases |

  # Verify exact count == 1 positive row per (expected case, arm, expected pair),
  # and forbid unexpected extra rows across ALL roster sources.
  ([
    $expected_cases[] as $c |
    $expected_pairs[] as $p |
    ("before", "after") as $a |
    ([$rows[] | select(.case_name == $c and .pair == $p and .arm == $a)]) as $hits |
    if ($hits | length) == 0 then
      {kind: "missing", case_name: $c, pair: $p, arm: $a}
    elif ($hits | length) > 1 then
      {kind: "duplicate", case_name: $c, pair: $p, arm: $a, count: ($hits | length)}
    elif ($hits[0].median_ns <= 0) then
      {kind: "non_positive", case_name: $c, pair: $p, arm: $a}
    else empty end
  ] + ([
    $rows[] |
    . as $row |
    select(($expected_cases | index($row.case_name)) == null) |
    {kind: "unexpected", case_name: $row.case_name, pair: $row.pair, arm: $row.arm}
  ] | unique_by([.kind, .case_name, .pair, .arm]))) as $roster_issues |
  (($roster_issues | length) == 0) as $roster_complete |

  ([$rows[] | select(.case_name == $primary and .arm == "before") | .median_ns]) as $prim_b |
  ([$rows[] | select(.case_name == $primary and .arm == "after") | .median_ns]) as $prim_a |
  (if ($prim_b | length) > 0 then ($prim_b | median) else null end) as $before_med |
  (if ($prim_a | length) > 0 then ($prim_a | median) else null end) as $after_med |
  (if $before_med != null and $after_med != null and $after_med > 0 then ($before_med / $after_med) else null end) as $ratio |

  ([
    $expected_pairs[] as $p |
    ([$rows[] | select(.case_name == $primary and .pair == $p and .arm == "before") | .median_ns]) as $pbl |
    ([$rows[] | select(.case_name == $primary and .pair == $p and .arm == "after") | .median_ns]) as $pal |
    if ($pbl | length) == 1 and ($pal | length) == 1 and $pbl[0] > 0 and $pal[0] > 0 then
      ($pbl[0] / $pal[0]) as $pr |
      (((($pal[0] - $pbl[0]) | fabs) / $pbl[0]) * 100.0) as $pdrift |
      {
        pair: $p,
        before_ns: ($pbl[0] | round3),
        after_ns: ($pal[0] | round3),
        ratio: ($pr | round4),
        drift_pct: ($pdrift | round2),
        exceeds_noise: ($pr >= (1.0 + ($aa_noise / 100.0)))
      }
    else
      {pair: $p, before_ns: ($pbl[0] // null), after_ns: ($pal[0] // null), ratio: null, drift_pct: null, exceeds_noise: false}
    end
  ]) as $primary_pairs |
  ([$primary_pairs[] | .exceeds_noise] | all) as $all_pairs_faster |
  ([$primary_pairs[] | .drift_pct | select(. != null)] | max // null) as $primary_max_drift |

  # Per-pair control drift checked strictly against declared aa_noise (no 3% floor).
  (
    if $control == "" then
      {
        checked: true,
        ok: false,
        limit_pct: $aa_noise,
        drift_pct: null,
        max_pair_drift_pct: null,
        pair_drifts: [],
        reason: "missing_control_case"
      }
    else
      ([
        $expected_pairs[] as $p |
        ([$rows[] | select(.case_name == $control and .pair == $p and .arm == "before") | .median_ns]) as $cbl |
        ([$rows[] | select(.case_name == $control and .pair == $p and .arm == "after") | .median_ns]) as $cal |
        if ($cbl | length) != 1 or ($cal | length) != 1 or $cbl[0] <= 0 or $cal[0] <= 0 then
          {pair: $p, ok: false, before_ns: ($cbl[0] // null), after_ns: ($cal[0] // null), drift_pct: null, reason: "missing_control_case"}
        else
          (((($cal[0] - $cbl[0]) | fabs) / $cbl[0]) * 100.0) as $pdrift |
          {
            pair: $p,
            ok: ($pdrift <= $aa_noise),
            before_ns: ($cbl[0] | round3),
            after_ns: ($cal[0] | round3),
            drift_pct: ($pdrift | round2)
          }
        end
      ]) as $ctrl_pairs |
      ([$rows[] | select(.case_name == $control and .arm == "before") | .median_ns]) as $cb_all |
      ([$rows[] | select(.case_name == $control and .arm == "after") | .median_ns]) as $ca_all |
      (if ($cb_all | length) == ($expected_pairs | length) and ($ca_all | length) == ($expected_pairs | length) then
        ($cb_all | median) as $cb |
        ($ca_all | median) as $ca |
        if $cb != null and $ca != null and $cb > 0 then
          (((($ca - $cb) | fabs) / $cb) * 100.0) as $agg_drift |
          ([$ctrl_pairs[] | .drift_pct | select(. != null)] | max // null) as $max_pdrift |
          (([$ctrl_pairs[] | .ok] | all) and ($agg_drift <= $aa_noise)) as $ctrl_ok |
          {
            checked: true,
            ok: $ctrl_ok,
            limit_pct: $aa_noise,
            drift_pct: ($agg_drift | round2),
            max_pair_drift_pct: $max_pdrift,
            before_ns: ($cb | round3),
            after_ns: ($ca | round3),
            pair_drifts: $ctrl_pairs,
            reason: (if $ctrl_ok then null else "control_pair_drift_exceeded" end)
          }
        else
          {
            checked: true,
            ok: false,
            limit_pct: $aa_noise,
            drift_pct: null,
            max_pair_drift_pct: null,
            pair_drifts: $ctrl_pairs,
            reason: "missing_control_case"
          }
        end
      else
        {
          checked: true,
          ok: false,
          limit_pct: $aa_noise,
          drift_pct: null,
          max_pair_drift_pct: null,
          pair_drifts: $ctrl_pairs,
          reason: "missing_control_case"
        }
      end)
    end
  ) as $ctrl |

  # 3% floor applies exclusively to guardrails, never to controls.
  (if $aa_noise > 3.0 then $aa_noise else 3.0 end) as $guard_limit |
  ([
    $expected_guardrails[] as $cname |
    ([$rows[] | select(.case_name == $cname and .arm == "before") | .median_ns]) as $gbl_all |
    ([$rows[] | select(.case_name == $cname and .arm == "after") | .median_ns]) as $gal_all |
    ([
      $expected_pairs[] as $p |
      ([$rows[] | select(.case_name == $cname and .pair == $p and .arm == "before") | .median_ns]) as $gpb |
      ([$rows[] | select(.case_name == $cname and .pair == $p and .arm == "after") | .median_ns]) as $gpa |
      if ($gpb | length) == 1 and ($gpa | length) == 1 and $gpb[0] > 0 and $gpa[0] > 0 then
        (((($gpa[0] - $gpb[0]) / $gpb[0]) * 100.0))
      else null end
    ]) as $raw_pair_deltas |
    (if ($gbl_all | length) == ($expected_pairs | length) and ($gal_all | length) == ($expected_pairs | length) then
      ($gbl_all | median) as $gb |
      ($gal_all | median) as $ga |
      if $gb != null and $ga != null and $gb > 0 then
        ((($ga - $gb) / $gb) * 100.0)
      else null end
    else null end) as $delta_pct |
    (
      if any($raw_pair_deltas[]; . == null) then false
      else ([$raw_pair_deltas[] | (. > $guard_limit)] | all)
      end
    ) as $regressed_all_pairs |
    {
      case_name: $cname,
      complete: (any($raw_pair_deltas[]; . == null) | not),
      delta_pct: (if $delta_pct == null then null else ($delta_pct | round2) end),
      pair_deltas_pct: ($raw_pair_deltas | map(if . == null then null else round2 end)),
      regressed_all_pairs: $regressed_all_pairs
    }
  ]) as $guardrails |

  ([$guardrails[] | select(.delta_pct != null)] | sort_by(-.delta_pct, .case_name) | .[0] // null) as $worst |
  (any($guardrails[]; .regressed_all_pairs)) as $guardrail_breach |
  (pct_drop($allocs_ba)) as $alloc_drop_pct |
  (pct_drop($bytes_ba)) as $bytes_drop_pct |
  ($roster_complete and ($ratio != null) and ($ratio >= 1.05) and $all_pairs_faster) as $timing_keep |
  (($alloc_drop_pct >= 20.0) or ($bytes_drop_pct >= 20.0)) as $alloc_keep |

  (
    if ($roster_complete | not) or ($ctrl.ok | not) then "BLOCKED"
    elif $guardrail_breach then "REVERT"
    elif $timing_keep then "KEEP"
    elif $alloc_keep then
      if $alloc_evidence == "verified_json" then "KEEP" else "KEEP_ALLOC_UNVERIFIED" end
    else "REVERT"
    end
  ) as $decision |

  (
    if $aa_verified != null then
      {
        method: "verified_aa_receipt",
        rule: "declared_aa_noise_pct >= ceil_0.1(max(aa.primary_max_pair_drift_pct, aa.control_max_pair_drift_pct))",
        declared_aa_noise_pct: $aa_noise,
        aa_receipt: $aa_verified.aa_receipt,
        aa_receipt_sha256: $aa_verified.aa_receipt_sha256,
        aa_control_case: $aa_verified.aa_control_case,
        aa_control_case_match: $aa_verified.aa_control_case_match,
        aa_primary_max_pair_drift_pct: $aa_verified.aa_primary_max_pair_drift_pct,
        aa_control_max_pair_drift_pct: $aa_verified.aa_control_max_pair_drift_pct,
        derived_min_band_pct: $aa_verified.derived_min_band_pct,
        run_primary_max_pair_drift_pct: $primary_max_drift,
        run_control_max_pair_drift_pct: $ctrl.max_pair_drift_pct
      }
    elif ($before_bin_sha != "unavailable") and ($before_bin_sha == $after_bin_sha) then
      ([($primary_max_drift // 0), ($ctrl.max_pair_drift_pct // 0)] | max | ceil_tenth) as $rec_band |
      {
        method: "aa_calibration_run",
        rule: "recommended_min_band_pct = ceil_0.1(max(run_primary_max_pair_drift_pct, run_control_max_pair_drift_pct))",
        declared_aa_noise_pct: $aa_noise,
        aa_receipt: null,
        aa_receipt_sha256: null,
        recommended_min_band_pct: $rec_band,
        run_primary_max_pair_drift_pct: $primary_max_drift,
        run_control_max_pair_drift_pct: $ctrl.max_pair_drift_pct
      }
    else
      {
        method: "manual_threshold",
        rule: "manual_unbacked_by_matching_aa_receipt",
        declared_aa_noise_pct: $aa_noise,
        aa_receipt: null,
        aa_receipt_sha256: null,
        run_primary_max_pair_drift_pct: $primary_max_drift,
        run_control_max_pair_drift_pct: $ctrl.max_pair_drift_pct
      }
    end
  ) as $aa_band_derivation |

  {
    schema: "frost-bench-baab/v1",
    base_revision: $base_sha,
    candidate_revision: $cand_sha,
    source_dirty: (if $source_dirty == "true" then true elif $source_dirty == "false" then false else null end),
    rustc: $rustc_version,
    before_arm_patched: $before_arm_patched,
    after_arm_patched: $after_arm_patched,
    before_bin_sha256: $before_bin_sha,
    after_bin_sha256: $after_bin_sha,
    variant_note: (if $variant_note == "" then null else $variant_note end),
    aa_receipt: (if $aa_receipt == "" then null else $aa_receipt end),
    roster_source: $roster_source,
    primary_case: $primary,
    control_case: $control,
    expected_guardrails: $expected_guardrails,
    roster_complete: $roster_complete,
    roster_issues: $roster_issues,
    rounds: $rounds,
    aa_noise_pct: $aa_noise,
    aa_band_derivation: $aa_band_derivation,
    before_median_ns: (if $before_med == null then null else ($before_med | round3) end),
    after_median_ns: (if $after_med == null then null else ($after_med | round3) end),
    speedup_ratio: (if $ratio == null then null else ($ratio | round4) end),
    primary_pairs: $primary_pairs,
    all_pairs_exceed_noise: $all_pairs_faster,
    control_stability: $ctrl,
    guardrail_limit_pct: $guard_limit,
    guardrail_breach: $guardrail_breach,
    guardrails: $guardrails,
    worst_guardrail: $worst,
    alloc_evidence: $alloc_evidence,
    allocs_before_after: $allocs_ba,
    bytes_before_after: $bytes_ba,
    decision: $decision
  }
  ' "$records_jsonl" >"$summary_json"

decision=$("$jq_bin" -r '.decision' "$summary_json")
before_ns=$("$jq_bin" -r 'if .before_median_ns == null then "NA" else (.before_median_ns | tostring) end' "$summary_json")
after_ns=$("$jq_bin" -r 'if .after_median_ns == null then "NA" else (.after_median_ns | tostring) end' "$summary_json")
speedup_ratio=$("$jq_bin" -r 'if .speedup_ratio == null then "NA" else (.speedup_ratio | tostring) end' "$summary_json")
worst_guardrail=$("$jq_bin" -r '
  if .worst_guardrail == null then "none:0.0%"
  else "\(.worst_guardrail.case_name):\(if .worst_guardrail.delta_pct >= 0 then "+" else "" end)\(.worst_guardrail.delta_pct)%"
  end
' "$summary_json")
guardrail_pairs_note=$("$jq_bin" -r '
  if .worst_guardrail == null or (.worst_guardrail.pair_deltas_pct | length) == 0 then ""
  else
    "guardrail_pairs=" + (
      [
        .worst_guardrail.pair_deltas_pct | to_entries[] |
        "p\(.key + 1):\(if .value == null then "NA" elif .value >= 0 then "+\(.value)%" else "\(.value)%" end)"
      ] | join(",")
    )
  end
' "$summary_json")

effective_cand_sha=$cand_sha
if [[ -z $effective_cand_sha ]]; then
  if [[ $decision == REVERT || $decision == BLOCKED ]]; then
    effective_cand_sha='none'
  else
    effective_cand_sha='unknown'
  fi
fi

if [[ -n $tsv_path ]]; then
  mkdir -p "$(dirname "$tsv_path")"
  if [[ ! -s $tsv_path ]]; then
    printf '%s\n' "$TSV_HEADER" >"$tsv_path"
  fi
  clean_notes=${notes//$'\t'/ }
  clean_notes=${clean_notes//$'\n'/ }
  if [[ -n $guardrail_pairs_note ]]; then
    if [[ -n $clean_notes ]]; then
      clean_notes="$clean_notes; $guardrail_pairs_note"
    else
      clean_notes=$guardrail_pairs_note
    fi
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$iter_id" "$hyp_id" "$bead_id" "$base_sha" "$effective_cand_sha" "$decision" "$bench_target" \
    "$primary_case" "$rounds" "$aa_noise_pct" "$before_ns" "$after_ns" "$speedup_ratio" \
    "$allocs_ba" "$bytes_ba" "$worst_guardrail" "$clean_notes" >>"$tsv_path"
fi

cat "$summary_json"
if [[ $decision == BLOCKED ]]; then
  roster_ok=$("$jq_bin" -r '.roster_complete' "$summary_json")
  ctrl_ok=$("$jq_bin" -r '.control_stability.ok' "$summary_json")
  if [[ $roster_ok != true ]]; then
    printf 'error: BAAB roster completeness check failed (missing or duplicate expected rows; see %s)\n' "$summary_json" >&2
  fi
  if [[ $ctrl_ok != true ]]; then
    printf 'error: BAAB control stability check failed (see %s)\n' "$summary_json" >&2
  fi
  exit 4
fi
