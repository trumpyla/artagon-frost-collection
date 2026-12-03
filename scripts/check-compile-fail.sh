#!/usr/bin/env bash
# Executable, Bash 3.2+; grades structured rustc JSON compile-fail probes by
# exact Cargo target name, exact relative file path, error code, outermost
# primary span line (`//^ TARGET(<probe>)`), offending diagnostic text (plus
# optional forbidden substring), executing positive sibling tests, fail-closed
# wrong-span decoy verification (`//^ ACTUAL(<probe>)` + `//^ TARGET(<probe>)`),
# and Rust-lexer-aware declared-probe exhaustiveness checks across `src/**/*.rs`.
#
# Exit codes for CLI subcommands (--grade-json, --grade-decoy-json,
# --verify-declared-probes):
#   0: check passed (stdout empty)
#   1: clean grading failure / mismatch or unexercised probe (stdout empty, stderr diagnostic)
#   2: usage, source/marker, parse, I/O, or tool error (stdout empty, stderr diagnostic)
set -euo pipefail
export LC_ALL=C

if ((BASH_VERSINFO[0] < 3 || (BASH_VERSINFO[0] == 3 && BASH_VERSINFO[1] < 2))); then
  printf 'Bash 3.2 or newer is required.\n' >&2
  exit 2
fi

CARGO_BIN=${CARGO:-cargo}
JQ_BIN=${JQ:-jq}

exercised_probes=$'\n'
exercised_decoys=$'\n'
unique_probes=0
unique_decoys=0
positive_runs=0

find_marker_line() {
  local source_file=$1 marker_kind=$2 probe=$3 marker line_no=0 found=0 line prefix trimmed
  if [[ ! -f $source_file || ! -r $source_file ]]; then
    printf 'error: cannot read source file %s\n' "$source_file" >&2
    return 1
  fi
  marker="//^ ${marker_kind}(${probe})"
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    line_no=$((line_no + 1))
    if [[ $line == *"$marker"* ]]; then
      if ((found != 0)); then
        printf 'error: duplicate marker %s in %s (lines %s and %s)\n' \
          "$marker" "$source_file" "$found" "$line_no" >&2
        return 1
      fi
      prefix=${line%%"$marker"*}
      trimmed=${prefix//[[:space:]]/}
      if [[ -z $trimmed ]]; then
        if ((line_no <= 1)); then
          printf 'error: caret marker %s on line 1 has no preceding line in %s\n' \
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
    printf 'error: missing marker %s in %s\n' "$marker" "$source_file" >&2
    return 1
  fi
  marker_line=$found
}

# Evaluates the structured rustc JSON grader against a resolved line number.
# Returns:
#   0: matched (jq exited 0 and emitted "true")
#   1: clean non-match on valid JSON (jq exited 1 and emitted "false")
#   2: jq/tool/parse/I/O error (diagnostic written to stderr)
eval_grade_json() {
  local target_name=$1 rel_file=$2 line_no=$3
  local expected_code=$4 expected_text=$5 json_file=$6 forbid_text=$7
  local jq_out='' jq_rc=0

  if [[ ! -f $json_file || ! -r $json_file ]]; then
    printf 'error: cannot read compiler JSON file %s\n' "$json_file" >&2
    return 2
  fi

  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  if jq_out=$("$JQ_BIN" -es \
    --arg target_name "$target_name" \
    --arg code "$expected_code" \
    --arg rel_file "$rel_file" \
    --arg needle "$expected_text" \
    --arg forbid "$forbid_text" \
    --argjson line "$line_no" \
    'def diag_text:
       (.message // "")
       + "\n"
       + ((.spans // []) | map(.label // "") | join("\n"))
       + "\n"
       + ((.children // []) | map(diag_text) | join("\n"));
     [ .[] | select(.reason == "compiler-message") ] as $messages
     | [ $messages[] | select(.message.level == "error") ] as $errors
     | (
         $forbid == ""
         or (
           any($messages[]; (.message | diag_text) | contains($forbid))
           | not
         )
       )
     and (
       [ $errors[]
         | select((.target.name // "") == $target_name)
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
               and (
                 ([while(. != null; .expansion.span)] | last) as $callsite
                 | (((($callsite.file_name // "") | gsub("\\\\"; "/")) == $rel_file))
                 and ($callsite.line_start | type == "number")
                 and ($callsite.line_end | type == "number")
                 and ($callsite.line_start <= $line and $line <= $callsite.line_end)
               )
             )
           )
         | select($diag_text | contains($needle))
       ] | length > 0
     )' "$json_file"); then
    jq_rc=0
  else
    jq_rc=$?
  fi

  jq_out=${jq_out%$'\r'}

  if ((jq_rc == 0)) && [[ $jq_out == true ]]; then
    return 0
  fi
  if ((jq_rc == 1)) && [[ $jq_out == false ]]; then
    return 1
  fi

  printf 'error: jq grader failed on %s (exit %s)\n' "$json_file" "$jq_rc" >&2
  return 2
}

grade_json_file() {
  local source_file=$1 target_name=$2 rel_file=$3 probe=$4
  local expected_code=$5 expected_text=$6 json_file=$7
  local forbid_text=${8:-} marker_kind=${9:-TARGET}
  local marker_line=0 rc=0

  find_marker_line "$source_file" "$marker_kind" "$probe" || return 2

  if eval_grade_json "$target_name" "$rel_file" "$marker_line" \
    "$expected_code" "$expected_text" "$json_file" "$forbid_text"; then
    return 0
  else
    rc=$?
  fi

  if ((rc == 1)); then
    printf 'error: probe %s failed grading (expected target=%s code=%s containing %s at %s:%s [%s])\n' \
      "$probe" "$target_name" "${expected_code:-<none>}" "$expected_text" "$rel_file" "$marker_line" "$marker_kind" >&2
    return 1
  fi

  printf 'error: probe %s could not be graded at %s:%s [%s] (grader error %s)\n' \
    "$probe" "$rel_file" "$marker_line" "$marker_kind" "$rc" >&2
  return 2
}

# Grades a fail-closed wrong-span decoy probe:
#   0: ACTUAL matched expected error AND TARGET cleanly did not match
#   1: ACTUAL failed to match expected error OR TARGET unexpectedly matched
#   2: source/marker error (including coincident ACTUAL == TARGET) or jq/parse/I/O error
grade_decoy_json_file() {
  local source_file=$1 target_name=$2 rel_file=$3 probe=$4
  local expected_code=$5 expected_text=$6 json_file=$7
  local marker_line=0 actual_line=0 target_line=0 rc=0

  find_marker_line "$source_file" ACTUAL "$probe" || return 2
  actual_line=$marker_line
  find_marker_line "$source_file" TARGET "$probe" || return 2
  target_line=$marker_line
  if ((actual_line == target_line)); then
    printf 'error: decoy probe %s ACTUAL and TARGET markers resolve to the same line (%s)\n' \
      "$probe" "$actual_line" >&2
    return 2
  fi

  if eval_grade_json "$target_name" "$rel_file" "$actual_line" \
    "$expected_code" "$expected_text" "$json_file" ""; then
    rc=0
  else
    rc=$?
  fi
  if ((rc == 1)); then
    printf 'error: decoy probe %s did not fail with expected %s (%s) at ACTUAL marker (%s:%s)\n' \
      "$probe" "${expected_code:-<none>}" "$expected_text" "$rel_file" "$actual_line" >&2
    return 1
  elif ((rc != 0)); then
    printf 'error: decoy probe %s ACTUAL check failed with grader error (%s) at %s:%s\n' \
      "$probe" "$rc" "$rel_file" "$actual_line" >&2
    return 2
  fi

  if eval_grade_json "$target_name" "$rel_file" "$target_line" \
    "$expected_code" "$expected_text" "$json_file" ""; then
    rc=0
  else
    rc=$?
  fi
  if ((rc == 0)); then
    printf 'error: wrong-span decoy probe %s unexpectedly passed grader at TARGET marker (%s:%s)\n' \
      "$probe" "$rel_file" "$target_line" >&2
    return 1
  elif ((rc != 1)); then
    printf 'error: decoy probe %s TARGET check failed with grader error (%s) at %s:%s\n' \
      "$probe" "$rc" "$rel_file" "$target_line" >&2
    return 2
  fi

  return 0
}

# Extracts declared `frost_compile_fail_probe = "..."` / `r#*"..."#*` values
# from one Rust source file using a Rust-lexer-aware jq filter:
# - Strips `//` line/doc comments and nested `/* ... */` block comments as
#   token-separating whitespace (quotes inside comments do not suppress `*/`).
# - Masks normal, byte, C, and raw strings (`"..."`, `b"..."`, `c"..."`,
#   `r#*"..."#*`, `br#*"..."#*`, `cr#*"..."#*`) as well as char/byte-char
#   literals and lifetimes (`'a`, `'r#ident`) so comments or fake attributes
#   inside literals are never confused with active `cfg` predicates.
# Emits one `probe:<value>` line per match to stdout; returns 2 on I/O or jq error.
extract_declared_probes_from_file() {
  local source_file=$1
  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  local jq_filter='
    def unescape_rust_str:
      if contains("\\") then
        gsub("(?<e>\\\\(?:\\r?\\n[ \\t\\r\\n]*|n|r|t|0|\\\\|\"|\u0027))";
          .e
          | if . == "\\n" then "\n"
            elif . == "\\r" then "\r"
            elif . == "\\t" then "\t"
            elif . == "\\0" then "\u0000"
            elif . == "\\\\" then "\\"
            elif . == "\\\"" then "\""
            elif . == "\\\u0027" then "\u0027"
            else ""
            end
        )
      else .
      end;
    def strip_and_mask:
      gsub(
        "(?<lc>//[^\\n]*)"
        + "|(?<bc>/\\*(?>(?:[^/*]++|/(?!\\*)|\\*(?!/)|\\g<bc>)*)\\*/)"
        + "|(?<ubc>/\\*[\\s\\S]*)"
        + "|(?<![A-Za-z0-9_])(?<bcr>[bc]r(?<bh>(?>#*))\"[\\s\\S]*?\"\\k<bh>)"
        + "|(?<![A-Za-z0-9_])r(?<rh>(?>#*))\"(?<rval>[\\s\\S]*?)\"\\k<rh>"
        + "|(?<![A-Za-z0-9_])(?<bcs>[bc]\"(?>(?:\\\\[\\s\\S]|[^\"\\\\]+)*)\")"
        + "|\"(?<sval>(?>(?:\\\\[\\s\\S]|[^\"\\\\]+)*))\""
        + "|(?<chr>(?:(?<![A-Za-z0-9_])b)?\u0027(?:\\\\(?:x[0-9A-Fa-f]{2}|u\\{[0-9A-Fa-f_]+\\}|[\\s\\S])|[^\u0027\\\\\\n\\r])\u0027)"
        + "|(?<lt>\u0027(?:r#)?[A-Za-z_][A-Za-z0-9_]*)"
        + "|(?<ctrl>[\u0001\u0002])";
        if .lc != null or .bc != null or .ubc != null then " "
        elif .rval != null then " \u0001" + (.rval | @base64) + "\u0002 "
        elif .sval != null then " \u0001" + (.sval | unescape_rust_str | @base64) + "\u0002 "
        else " @ "
        end
      );
    strip_and_mask
    | [ match("(?<![A-Za-z0-9_])(?:r#)?frost_compile_fail_probe\\s*=\\s*\u0001([A-Za-z0-9+/=]*)\u0002"; "g")
        | .captures[0].string
        | @base64d
        | gsub("\\x00"; "\\0")
        | gsub("\\r"; "\\r")
        | gsub("\\n"; "\\n")
        | "probe:" + .
      ]
    | .[]
  '

  if [[ ! -f $source_file || ! -r $source_file ]]; then
    printf 'error: cannot read source file %s\n' "$source_file" >&2
    return 2
  fi

  local jq_rc=0
  if "$JQ_BIN" -Rsr "$jq_filter" "$source_file"; then
    jq_rc=0
  else
    jq_rc=$?
  fi
  if ((jq_rc != 0)); then
    printf 'error: jq probe extraction failed on %s (exit %s)\n' "$source_file" "$jq_rc" >&2
    return 2
  fi
}

# Audits all declared probes in a single `.rs` file or recursively across all
# `*.rs` files under a directory (deterministic C-locale sorted order).
# Returns:
#   0: every declared probe/decoy was exercised
#   1: one or more declared probes/decoys were not exercised
#   2: missing/unreadable path, discovery error, empty directory, or jq error
verify_declared_probes_exercised() {
  local source_path=$1 target_name=$2
  local -a files=()
  local list_file='' file='' extracted='' line='' declared='' key=''
  local missing=0 i=0 j=0 key_path=''

  if [[ -f $source_path ]]; then
    if [[ ! -r $source_path ]]; then
      printf 'error: cannot read source file %s\n' "$source_path" >&2
      return 2
    fi
    files=("$source_path")
  elif [[ -d $source_path ]]; then
    if [[ ! -r $source_path || ! -x $source_path ]]; then
      printf 'error: cannot read source directory %s\n' "$source_path" >&2
      return 2
    fi
    list_file=$(mktemp "${TMPDIR:-/tmp}/frost-probe-files.XXXXXX") || return 2
    if ! find "$source_path" \( -type f -o -type l \) -name '*.rs' -print0 >"$list_file"; then
      rm -f -- "$list_file"
      printf 'error: failed to discover Rust source files under %s\n' "$source_path" >&2
      return 2
    fi
    while IFS= read -r -d '' file; do
      files+=("$file")
    done <"$list_file"
    rm -f -- "$list_file"
    if ((${#files[@]} == 0)); then
      printf 'error: no Rust source files (*.rs) found under %s\n' "$source_path" >&2
      return 2
    fi
    for ((i = 1; i < ${#files[@]}; i++)); do
      key_path=${files[i]}
      j=$((i - 1))
      while ((j >= 0)) && [[ ${files[j]} > $key_path ]]; do
        files[j + 1]=${files[j]}
        j=$((j - 1))
      done
      files[j + 1]=$key_path
    done
  else
    printf 'error: cannot read source path %s\n' "$source_path" >&2
    return 2
  fi

  for file in "${files[@]}"; do
    if ! extracted=$(extract_declared_probes_from_file "$file"); then
      return 2
    fi
    if [[ -z $extracted ]]; then
      continue
    fi
    while IFS= read -r line; do
      line=${line%$'\r'}
      if [[ $line != probe:* ]]; then
        printf 'error: unexpected probe extractor output for %s: %s\n' "$file" "$line" >&2
        return 2
      fi
      declared=${line#probe:}
      key="${target_name}:${declared}"
      if [[ $declared == decoy_* ]]; then
        if [[ $exercised_decoys != *$'\n'"$key"$'\n'* ]]; then
          printf 'error: declared decoy probe %s in %s was not exercised\n' "$declared" "$file" >&2
          missing=1
        fi
      else
        if [[ $exercised_probes != *$'\n'"$key"$'\n'* ]]; then
          printf 'error: declared compile-fail probe %s in %s was not exercised\n' "${declared:-<empty>}" "$file" >&2
          missing=1
        fi
      fi
    done <<<"$extracted"
  done

  if ((missing != 0)); then
    return 1
  fi
}

if [[ ${1:-} == --grade-json ]]; then
  if (($# < 8 || $# > 9)); then
    printf 'Usage: %s --grade-json <source> <target> <rel-file> <probe> <code> <text> <json> [forbid-text]\n' "$0" >&2
    exit 2
  fi
  grade_json_file "$2" "$3" "$4" "$5" "$6" "$7" "$8" "${9:-}" TARGET
  exit $?
fi

if [[ ${1:-} == --grade-decoy-json ]]; then
  if (($# != 8)); then
    printf 'Usage: %s --grade-decoy-json <source> <target> <rel-file> <probe> <code> <text> <json>\n' "$0" >&2
    exit 2
  fi
  grade_decoy_json_file "$2" "$3" "$4" "$5" "$6" "$7" "$8"
  exit $?
fi

if [[ ${1:-} == --verify-declared-probes ]]; then
  if (($# < 3)); then
    printf 'Usage: %s --verify-declared-probes <source-file-or-dir> <target> [probe ...]\n' "$0" >&2
    exit 2
  fi
  verify_source=$2
  verify_target=$3
  shift 3
  while (($# > 0)); do
    verify_probe=$1
    shift
    if [[ $verify_probe == decoy_* ]]; then
      exercised_decoys+="${verify_target}:${verify_probe}"$'\n'
    else
      exercised_probes+="${verify_target}:${verify_probe}"$'\n'
    fi
  done
  verify_declared_probes_exercised "$verify_source" "$verify_target"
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
  local manifest=$1 target_name=$2 profile=$3
  local log_file="$temporary/positive_${target_name}_${profile}.log"
  local status=0

  set +e
  case "$profile" in
    default)
      "$CARGO_BIN" test --manifest-path "$manifest" --lib --locked >"$log_file" 2>&1
      status=$?
      ;;
    no-default)
      "$CARGO_BIN" test --manifest-path "$manifest" --lib --no-default-features --locked >"$log_file" 2>&1
      status=$?
      ;;
    all)
      "$CARGO_BIN" test --manifest-path "$manifest" --lib --all-features --locked >"$log_file" 2>&1
      status=$?
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac
  set -e

  if ((status != 0)); then
    printf 'error: positive sibling tests failed for %s (%s)\n' "$target_name" "$profile" >&2
    if [[ -s $log_file ]]; then
      cat "$log_file" >&2
    fi
    return "$status"
  fi
  positive_runs=$((positive_runs + 1))
}

run_negative_probe() {
  local manifest=$1 source_file=$2 target_name=$3 rel_file=$4
  local profile=$5 probe=$6 code=$7 needle=$8 expect_mode=$9
  local forbid_text=${10:-}
  local out_file="$temporary/${target_name}_${probe}_${profile}.json"
  local err_file="$temporary/${target_name}_${probe}_${profile}.stderr"
  local cfg_arg="frost_compile_fail_probe=\"$probe\""
  local status=0 rc=0

  set +e
  case "$profile" in
    default)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"
      status=$?
      ;;
    no-default)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --no-default-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"
      status=$?
      ;;
    all)
      "$CARGO_BIN" rustc --manifest-path "$manifest" --lib --all-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"
      status=$?
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac
  set -e

  if ((status == 0)); then
    printf 'error: negative probe %s (%s:%s) unexpectedly compiled\n' "$probe" "$target_name" "$profile" >&2
    if [[ -s $err_file ]]; then
      cat "$err_file" >&2
    fi
    return 1
  fi

  if [[ $expect_mode == reject ]]; then
    if grade_decoy_json_file "$source_file" "$target_name" "$rel_file" "$probe" \
      "$code" "$needle" "$out_file"; then
      rc=0
    else
      rc=$?
    fi
    if ((rc != 0)); then
      if [[ -s $err_file ]]; then
        cat "$err_file" >&2
      fi
      return "$rc"
    fi
    if [[ $exercised_decoys != *$'\n'"${target_name}:${probe}"$'\n'* ]]; then
      unique_decoys=$((unique_decoys + 1))
      exercised_decoys+="${target_name}:${probe}"$'\n'
    fi
    return 0
  fi

  if grade_json_file "$source_file" "$target_name" "$rel_file" "$probe" \
    "$code" "$needle" "$out_file" "$forbid_text" TARGET; then
    rc=0
  else
    rc=$?
  fi
  if ((rc != 0)); then
    if [[ -s $err_file ]]; then
      cat "$err_file" >&2
    fi
    return "$rc"
  fi
  if [[ $exercised_probes != *$'\n'"${target_name}:${probe}"$'\n'* ]]; then
    unique_probes=$((unique_probes + 1))
    exercised_probes+="${target_name}:${probe}"$'\n'
  fi
}

domain_manifest="$root/crates/frost-collections/verification/domain-downstream/Cargo.toml"
domain_src_dir="$root/crates/frost-collections/verification/domain-downstream/src"
domain_source="$domain_src_dir/lib.rs"
domain_target="frost_domain_downstream"
int_manifest="$root/crates/frost-collections/verification/int-key-downstream/Cargo.toml"
int_src_dir="$root/crates/frost-collections/verification/int-key-downstream/src"
int_source="$int_src_dir/lib.rs"
int_target="frost_int_downstream"

# 1. Execute positive sibling unit test suites under matching feature profiles.
run_positive_sibling "$domain_manifest" "$domain_target" no-default
run_positive_sibling "$domain_manifest" "$domain_target" all
run_positive_sibling "$int_manifest" "$int_target" default

# 2. Negative compile-fail probes with exact target, exact file, primary-span,
#    error-code, and offending trait/path/syntax checks across all probes.
checked=0
for profile in no-default all; do
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0433_private_path E0433 "__private" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0433_traits_private_path E0433 "__private" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_local_continuum_extensional E0277 "ExtensionalDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0119_manual_extensional E0119 "ExtensionalDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_continuum_is_subset E0277 "ExtensionalDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0369_continuum_eq E0369 "Interval<LocalContinuum>" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lower_end_evil E0277 "LowerEnd" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_upper_end_evil E0277 "UpperEnd" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_density_for_evil E0277 "DensityFor" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0271_dense_discrete E0271 "Discrete" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_dense_covered E0277 "CoveredDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_snowflake_interval_key E0277 "IntervalKey" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_big_rational_word_codec E0277 "WordCodec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_order_only_word_codec E0277 "WordCodec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_dense_ordered E0277 "OrderedDomain" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_unit_u128_bounded E0277 "BoundedCardinality" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_u128_unit_bounded E0277 "BoundedCardinality" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_u64_u64_bounded E0277 "BoundedCardinality" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_nz128_nz128_ranked E0277 "Ranked" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0277_lex_u128_u128_ranked E0277 "Ranked" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0271_mychar_cover_preserving E0271 "CoverSpec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0271_myu128_bounded_cardinality E0271 "BoundedSpec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0271_full_u128_count E0271 "BoundedSpec" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0046_incomplete_domain_query E0046 "is_cover_query" accept
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    e0080_bounded_domain_inverted_range E0080 "bounded_domain! lower bound must be <= upper bound" accept "recursion limit"
  checked=$((checked + 1))
  run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" "$profile" \
    bounded_domain_bad_syntax "" "invalid \`bounded_domain!\` syntax" accept "recursion limit"
  checked=$((checked + 1))
done

run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" all \
  e0277_std_system_time_is_subset E0277 "ExtensionalDomain" accept
checked=$((checked + 1))
run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" all \
  e0369_std_instant_eq E0369 "Interval<Instant>" accept
checked=$((checked + 1))

run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0308_distinct_domains E0308 "OrderId" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0119_manual_int_key E0119 "IntKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0277_snowflake_interval_key E0277 "IntervalKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0277_big_rational_int_key E0277 "IntKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0277_big_rational_interval_key E0277 "IntervalKey" accept
checked=$((checked + 1))
run_negative_probe "$int_manifest" "$int_source" "$int_target" "src/lib.rs" default \
  e0277_tick_u128_int_key E0277 "IntWord" accept
checked=$((checked + 1))

# 3. Fail-closed wrong-span decoy: MUST match ACTUAL and MUST be rejected at TARGET.
run_negative_probe "$domain_manifest" "$domain_source" "$domain_target" "src/lib.rs" no-default \
  decoy_wrong_span_e0277 E0277 "ExtensionalDomain" reject

# 4. Fail closed if any declared downstream probe was skipped across `src/**/*.rs`.
verify_declared_probes_exercised "$domain_src_dir" "$domain_target"
verify_declared_probes_exercised "$int_src_dir" "$int_target"

printf 'Verified %s structured compile-fail probe runs across %s probes (%s positive sibling test runs + %s fail-closed wrong-span decoy rejected).\n' \
  "$checked" "$unique_probes" "$positive_runs" "$unique_decoys"
