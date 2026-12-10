#!/usr/bin/env bash
# Paired BAAB (before -> after -> after -> before) frozen-binary benchmark comparison
# runner using the shared atomic mkdir quiet-host lock and the unified Karpathy TSV schema.
# Compatible with Bash 3.2+ and 5.x (no eval, mapfile, or associative arrays).
set -euo pipefail
export LC_ALL=C

readonly FILTER_RE='^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$'
readonly CSV_HEADER='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'
readonly TSV_HEADER=$'iter\thyp_id\tbead_id\tbase_sha\tcand_sha\tdecision\tbench_target\tprimary_case\trounds\taa_noise_pct\tbefore_ns\tafter_ns\tspeedup_ratio\tallocs_before_after\tbytes_before_after\tworst_guardrail_and_delta\tnotes'

usage() {
  printf 'usage: %s --before-bin PATH --after-bin PATH --primary-case NAME [options]\n' "$0" >&2
  exit 2
}

script_dir=$(cd "$(dirname "$0")" && pwd -P)
jq_bin=${JQ:-jq}
lock_script="$script_dir/bench-lock.sh"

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
cand_sha='unknown'
bench_target='unknown'
allocs_ba='0/0'
bytes_ba='0/0'
notes=''
use_lock=1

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
    --control-case)
      (($# >= 2)) || usage
      control_case=$2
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
      shift 2
      ;;
    --bytes-before-after)
      (($# >= 2)) || usage
      bytes_ba=$2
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

validate_csv_file() {
  local path=$1
  local first_line=''
  if [[ ! -s $path ]]; then
    printf 'error: empty benchmark CSV: %s\n' "$path" >&2
    return 1
  fi
  IFS= read -r first_line <"$path"
  first_line=${first_line%$'\r'}
  if [[ $first_line != "$CSV_HEADER" ]]; then
    printf 'error: unexpected CSV header in %s: %s\n' "$path" "$first_line" >&2
    return 1
  fi
  return 0
}

run_baab_sequence() {
  local r=1
  local step=0
  local arm=''
  local bin=''
  local csv=''
  local err=''
  local pair_idx=0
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
      validate_csv_file "$csv"
    done
  done
}

# Acquire quiet-host lock for the entire BAAB sequence so no concurrent runs overlap.
if ((use_lock == 1)); then
  "$lock_script" -- "$0" \
    --no-lock \
    --before-bin "$before_bin" \
    --after-bin "$after_bin" \
    --primary-case "$primary_case" \
    --control-case "$control_case" \
    --filter "$bench_filter" \
    --tags "$bench_tags" \
    --scaling "$bench_scaling" \
    --rounds "$rounds" \
    --aa-noise-pct "$aa_noise_pct" \
    --out-dir "$out_dir" \
    --tsv "$tsv_path" \
    --iter "$iter_id" \
    --hyp-id "$hyp_id" \
    --bead-id "$bead_id" \
    --base-sha "$base_sha" \
    --cand-sha "$cand_sha" \
    --bench-target "$bench_target" \
    --allocs-before-after "$allocs_ba" \
    --bytes-before-after "$bytes_ba" \
    --notes "$notes"
  exit $?
fi

run_baab_sequence

# Assemble parsed rows from all BAAB CSV files into one JSON stream for deterministic jq aggregation.
records_jsonl="$out_dir/records.jsonl"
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
    csv="$out_dir/r${r}_s${step}_p${pair_idx}_${arm}.csv"
    # shellcheck disable=SC2016
    "$jq_bin" -Rc --arg arm "$arm" --argjson pair "$pair_idx" '
      gsub("\r$"; "") |
      select(length > 0 and (startswith("case,") | not) and (startswith("#") | not)) |
      split(",") |
      select(length == 12) |
      {pair: $pair, arm: $arm, case_name: .[0], median_ns: (.[2] | tonumber)}
    ' "$csv" >>"$records_jsonl"
  done
done

summary_json="$out_dir/baab-summary.json"
# shellcheck disable=SC2016
"$jq_bin" -s \
  --arg primary "$primary_case" \
  --arg control "$control_case" \
  --argjson rounds "$rounds" \
  --argjson aa_noise "$aa_noise_pct" \
  --arg allocs_ba "$allocs_ba" \
  --arg bytes_ba "$bytes_ba" \
  '
  def median:
    sort |
    if length == 0 then null
    elif (length % 2) == 1 then .[(length / 2 | floor)]
    else (.[(length / 2) - 1] + .[(length / 2)]) / 2
    end;
  def pct_drop($spec):
    ($spec | split("/")) as $p |
    if ($p | length) == 2 and ($p[0] | test("^[0-9]+$")) and ($p[1] | test("^[0-9]+$")) and (($p[0] | tonumber) > 0) then
      ((($p[0] | tonumber) - ($p[1] | tonumber)) / ($p[0] | tonumber)) * 100.0
    else 0.0 end;
  def is_control_name:
    (. | test("(^|\\.)(std|btree|sorted_spans_control|sorted_vec|sorted_positions|std_hash_|native_|raw_)"));

  . as $rows |
  ([$rows[] | select(.case_name == $primary and .arm == "before") | .median_ns]) as $prim_b |
  ([$rows[] | select(.case_name == $primary and .arm == "after") | .median_ns]) as $prim_a |
  if ($prim_b | length) == 0 or ($prim_a | length) == 0 then
    error("primary case \($primary) missing from BAAB output")
  else
    ($prim_b | median) as $before_med |
    ($prim_a | median) as $after_med |
    ($before_med / $after_med) as $ratio |
    ([$rows[] | .pair] | unique) as $pairs |
    ([ $pairs[] as $p |
       ([$rows[] | select(.case_name == $primary and .pair == $p and .arm == "before") | .median_ns][0]) as $pb |
       ([$rows[] | select(.case_name == $primary and .pair == $p and .arm == "after") | .median_ns][0]) as $pa |
       (($pb / $pa) >= 1.0 + ($aa_noise / 100.0))
     ] | all) as $all_pairs_faster |
    (if $control != "" then
      ([$rows[] | select(.case_name == $control and .arm == "before") | .median_ns] | median) as $cb |
      ([$rows[] | select(.case_name == $control and .arm == "after") | .median_ns] | median) as $ca |
      if $cb == null or $ca == null or $cb <= 0 then
        {checked: true, ok: false, drift_pct: 999.0, reason: "missing_control_case"}
      else
        ((($ca - $cb) | fabs) / $cb * 100.0) as $drift |
        {
          checked: true,
          ok: ($drift <= (if $aa_noise > 3.0 then $aa_noise else 3.0 end)),
          drift_pct: (($drift * 100 | round) / 100),
          before_ns: $cb,
          after_ns: $ca
        }
      end
    else
      {checked: false, ok: true, drift_pct: 0.0}
    end) as $ctrl |
    (if $aa_noise > 3.0 then $aa_noise else 3.0 end) as $guard_limit |
    ([ ([$rows[] | .case_name] | unique)[] |
       select(. != $primary and . != $control and (is_control_name | not)) |
       . as $cname |
       ([$rows[] | select(.case_name == $cname and .arm == "before") | .median_ns] | median) as $gb |
       ([$rows[] | select(.case_name == $cname and .arm == "after") | .median_ns] | median) as $ga |
       select($gb != null and $ga != null and $gb > 0) |
       ((($ga - $gb) / $gb) * 100.0) as $delta_pct |
       ([ $pairs[] as $p |
          ([$rows[] | select(.case_name == $cname and .pair == $p and .arm == "before") | .median_ns][0]) as $gpb |
          ([$rows[] | select(.case_name == $cname and .pair == $p and .arm == "after") | .median_ns][0]) as $gpa |
          ($gpb != null and $gpa != null and (((($gpa - $gpb) / $gpb) * 100.0) > $guard_limit))
        ] | all) as $regressed_all_pairs |
       {case_name: $cname, delta_pct: (($delta_pct * 100 | round) / 100), regressed_all_pairs: $regressed_all_pairs}
     ]) as $guardrails |
    ($guardrails | sort_by(-.delta_pct) | .[0] // null) as $worst |
    (any($guardrails[]; .regressed_all_pairs)) as $guardrail_breach |
    (pct_drop($allocs_ba)) as $alloc_drop_pct |
    (pct_drop($bytes_ba)) as $bytes_drop_pct |
    ((($ratio >= 1.05) and $all_pairs_faster) or ($alloc_drop_pct >= 20.0) or ($bytes_drop_pct >= 20.0)) as $meets_gain |
    (if ($ctrl.ok | not) then "BLOCKED"
     elif ($meets_gain and ($guardrail_breach | not)) then "KEEP"
     else "REVERT" end) as $decision |
    {
      schema: "frost-bench-baab/v1",
      primary_case: $primary,
      control_case: (if $control == "" then null else $control end),
      rounds: $rounds,
      aa_noise_pct: $aa_noise,
      before_median_ns: (($before_med * 1000 | round) / 1000),
      after_median_ns: (($after_med * 1000 | round) / 1000),
      speedup_ratio: (($ratio * 10000 | round) / 10000),
      all_pairs_exceed_noise: $all_pairs_faster,
      control_stability: $ctrl,
      guardrail_limit_pct: $guard_limit,
      guardrail_breach: $guardrail_breach,
      worst_guardrail: $worst,
      decision: $decision
    }
  end
  ' "$records_jsonl" >"$summary_json"

decision=$("$jq_bin" -r '.decision' "$summary_json")
before_ns=$("$jq_bin" -r '.before_median_ns' "$summary_json")
after_ns=$("$jq_bin" -r '.after_median_ns' "$summary_json")
speedup_ratio=$("$jq_bin" -r '.speedup_ratio' "$summary_json")
worst_guardrail=$("$jq_bin" -r '
  if .worst_guardrail == null then "none:0.0%"
  else "\(.worst_guardrail.case_name):\(if .worst_guardrail.delta_pct >= 0 then "+" else "" end)\(.worst_guardrail.delta_pct)%"
  end
' "$summary_json")

if [[ -n $tsv_path ]]; then
  mkdir -p "$(dirname "$tsv_path")"
  if [[ ! -s $tsv_path ]]; then
    printf '%s\n' "$TSV_HEADER" >"$tsv_path"
  fi
  clean_notes=${notes//$'\t'/ }
  clean_notes=${clean_notes//$'\n'/ }
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$iter_id" "$hyp_id" "$bead_id" "$base_sha" "$cand_sha" "$decision" "$bench_target" \
    "$primary_case" "$rounds" "$aa_noise_pct" "$before_ns" "$after_ns" "$speedup_ratio" \
    "$allocs_ba" "$bytes_ba" "$worst_guardrail" "$clean_notes" >>"$tsv_path"
fi

cat "$summary_json"
if [[ $decision == BLOCKED ]]; then
  printf 'error: BAAB control stability check failed (see %s)\n' "$summary_json" >&2
  exit 4
fi
