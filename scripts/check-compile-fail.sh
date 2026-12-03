#!/usr/bin/env bash
# Executable, Bash 3.2+; grades structured rustc JSON compile-fail probes by
# exact error code, primary span file/line (`//^ TARGET(<probe>)`), offending
# trait/path substring, compiling positive siblings, and wrong-span decoy rejection.
set -euo pipefail
export LC_ALL=C

if ((BASH_VERSINFO[0] < 3 || (BASH_VERSINFO[0] == 3 && BASH_VERSINFO[1] < 2))); then
  printf 'Bash 3.2 or newer is required.\n' >&2
  exit 2
fi

CARGO_BIN=${CARGO:-cargo}
JQ_BIN=${JQ:-jq}

find_target_line() {
  local source_file=$1 probe=$2 marker line_no=0 found=0 line prefix trimmed
  marker="//^ TARGET($probe)"
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    line_no=$((line_no + 1))
    if [[ $line == *"$marker"* ]]; then
      if ((found != 0)); then
        printf 'error: duplicate target marker %s in %s (lines %s and %s)\n' \
          "$marker" "$source_file" "$found" "$line_no" >&2
        return 1
      fi
      prefix=${line%%"$marker"*}
      trimmed=${prefix//[[:space:]]/}
      if [[ -z $trimmed ]]; then
        if ((line_no <= 1)); then
          printf 'error: caret target marker %s on line 1 has no preceding line in %s\n' \
            "$marker" "$source_file" >&2
          return 1
        fi
        found=$((line_no - 1))
      else
        found=$line_no
      fi
    fi
  done <"$source_file"
  if ((found == 0)); then
    printf 'error: missing target marker %s in %s\n' "$marker" "$source_file" >&2
    return 1
  fi
  target_line=$found
}

grade_json_file() {
  local source_file=$1 rel_file=$2 probe=$3 expected_code=$4 expected_text=$5 json_file=$6
  local target_line=0
  find_target_line "$source_file" "$probe" || return 1

  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  if "$JQ_BIN" -es \
    --arg code "$expected_code" \
    --arg rel_file "$rel_file" \
    --arg needle "$expected_text" \
    --argjson line "$target_line" \
    '[ .[]
       | select(.reason == "compiler-message" and .message.level == "error")
       | select((.message.code.code // "") == $code)
       | . as $item
       | (
           ($item.message.message // "")
           + "\n"
           + (($item.message.spans // []) | map(.label // "") | join("\n"))
           + "\n"
           + (($item.message.children // []) | map(.message // "") | join("\n"))
         ) as $diag_text
       | select(
           any(($item.message.spans // [])[];
             .is_primary == true
             and ((.file_name // "") | gsub("\\\\"; "/") | endswith($rel_file))
             and (.line_start <= $line and $line <= .line_end)
           )
         )
       | select($diag_text | contains($needle))
     ] | length > 0' "$json_file" >/dev/null 2>&1; then
    return 0
  fi

  printf 'error: probe %s failed grading (expected %s containing %s at %s:%s)\n' \
    "$probe" "$expected_code" "$expected_text" "$rel_file" "$target_line" >&2
  return 1
}

if [[ ${1:-} == --grade-json ]]; then
  if (($# != 7)); then
    printf 'Usage: %s --grade-json <source> <rel-file> <probe> <code> <text> <json>\n' "$0" >&2
    exit 2
  fi
  grade_json_file "$2" "$3" "$4" "$5" "$6" "$7"
  exit $?
fi

if (($# > 1)) || [[ ${1:-} == -* ]]; then
  printf 'Usage: %s [project-root]\n' "$0" >&2
  exit 2
fi

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P) || exit 1
root=$(cd -- "${1:-$script_dir/..}" && pwd -P) || exit 1
readonly root

temporary=$(mktemp -d "${TMPDIR:-/tmp}/frost-compile-fail.XXXXXX") || exit 1
readonly temporary
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

run_positive_sibling() {
  local manifest=$1 profile=$2
  case "$profile" in
    default)
      "$CARGO_BIN" check --manifest-path "$manifest" --lib --locked >/dev/null
      ;;
    no-default)
      "$CARGO_BIN" check --manifest-path "$manifest" --lib --no-default-features --locked >/dev/null
      ;;
    all)
      "$CARGO_BIN" check --manifest-path "$manifest" --lib --all-features --locked >/dev/null
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac
}

run_negative_probe() {
  local manifest=$1 source_file=$2 rel_file=$3 profile=$4 probe=$5 code=$6 needle=$7 expect_reject=$8
  local out_file="$temporary/${probe}_${profile}.json"
  local cfg_arg="frost_compile_fail_probe=\"$probe\""
  local status=0

  set +e
  case "$profile" in
    default)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>/dev/null
      status=$?
      ;;
    no-default)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --no-default-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>/dev/null
      status=$?
      ;;
    all)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --all-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>/dev/null
      status=$?
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac
  set -e

  if ((status == 0)); then
    printf 'error: negative probe %s (%s) unexpectedly compiled\n' "$probe" "$profile" >&2
    return 1
  fi

  if [[ $expect_reject == reject ]]; then
    if grade_json_file "$source_file" "$rel_file" "$probe" "$code" "$needle" "$out_file" 2>/dev/null; then
      printf 'error: wrong-span decoy probe %s (%s) unexpectedly passed grader\n' "$probe" "$profile" >&2
      return 1
    fi
    return 0
  fi

  grade_json_file "$source_file" "$rel_file" "$probe" "$code" "$needle" "$out_file"
}

domain_manifest="$root/crates/frost-collections/verification/domain-downstream/Cargo.toml"
domain_source="$root/crates/frost-collections/verification/domain-downstream/src/lib.rs"
int_manifest="$root/crates/frost-collections/verification/int-key-downstream/Cargo.toml"
int_source="$root/crates/frost-collections/verification/int-key-downstream/src/lib.rs"

# 1. Compiling positive sibling controls under matching features.
run_positive_sibling "$domain_manifest" no-default
run_positive_sibling "$domain_manifest" all
run_positive_sibling "$int_manifest" default

# 2. Negative compile-fail probes with primary-span + code + offending bound/path checks.
checked=0
for profile in no-default all; do
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0433_private_path E0433 "__private" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0277_continuum_is_subset E0277 "ExtensionalDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0369_continuum_eq E0369 "Interval<LocalContinuum>" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0271_mychar_cover_preserving E0271 "CoverSpec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0271_full_u128_count E0271 "BoundedSpec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0046_incomplete_domain_query E0046 "is_cover_query" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" "$profile" \
    e0119_manual_extensional E0119 "ExtensionalDomain" accept
  checked=$((checked + 1))
done

run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" all \
  e0277_std_system_time_is_subset E0277 "ExtensionalDomain" accept
checked=$((checked + 1))
run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" all \
  e0369_std_instant_eq E0369 "Interval<Instant>" accept
checked=$((checked + 1))

run_negative_probe "$int_manifest" "$int_source" "src/lib.rs" default \
  e0308_distinct_domains E0308 "OrderId" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "src/lib.rs" default \
  e0119_manual_int_key E0119 "IntKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "src/lib.rs" default \
  e0277_snowflake_interval_key E0277 "IntervalKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "src/lib.rs" default \
  e0277_big_rational_int_key E0277 "IntKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "src/lib.rs" default \
  e0277_tick_u128_int_key E0277 "IntWord" accept
checked=$((checked + 1))

# 3. Wrong-span same-code decoy MUST be rejected by the grader.
run_negative_probe "$domain_manifest" "$domain_source" "src/lib.rs" no-default \
  decoy_wrong_span_e0277 E0277 "ExtensionalDomain" reject

printf 'Verified %s structured compile-fail probes (3 positive siblings + 1 wrong-span decoy rejected).\n' "$checked"
