#!/usr/bin/env bash
# Executable, Bash 3.2+; grades structured rustc JSON compile-fail probes by
# exact Cargo target name, exact relative file path, error code, outermost
# primary span line (`//^ TARGET(<probe>)`), offending diagnostic text (plus
# optional forbidden substring and unconditional `unexpected_cfgs` veto),
# executing positive sibling tests, fail-closed wrong-span decoy verification
# (`//^ ACTUAL(<probe>)` + `//^ TARGET(<probe>)`), compiler-backed `dep-info`
# source-inventory checks across `src/**/*.rs`, test-mode scheduled-cfg
# `unexpected_cfgs` checks, and compiler-enforced declared-probe completeness
# (`build.rs` + `forbid(unexpected_cfgs)` + live empty-allowlist anti-vacuity
# gates).
#
# Exit codes for CLI subcommands (--grade-json, --grade-decoy-json,
# --check-unexpected-cfgs-json, --check-source-inventory,
# --validate-probe-name):
#   0: check passed (stdout empty)
#   1: clean grading/gate/inventory failure or mismatch (stdout empty, stderr diagnostic)
#   2: usage, validation, source/marker, parse, I/O, or tool error (stdout empty, stderr diagnostic)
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
unexpected_cfgs_gates=0
source_inventory_checks=0
dep_graph_checks=0

validate_probe_name() {
  local probe=$1
  if [[ ! $probe =~ ^[A-Za-z0-9_]+$ ]]; then
    printf 'error: invalid compile-fail probe name %s (expected ^[A-Za-z0-9_]+$)\n' "${probe:-<empty>}" >&2
    return 2
  fi
}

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
# Unconditionally rejects any `unexpected_cfgs` diagnostic across all levels and
# targets so an unscheduled probe nested inside an active probe cannot pass.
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
    'def has_code($c):
       ((.code.code // "") == $c)
       or any((.children // [])[]; has_code($c));
     def diag_text:
       (.message // "")
       + "\n"
       + ((.spans // []) | map(.label // "") | join("\n"))
       + "\n"
       + ((.children // []) | map(diag_text) | join("\n"));
     [ .[] | select(.reason == "compiler-message") ] as $messages
     | [ $messages[] | select(.message.level == "error") ] as $errors
     | (
         any($messages[]; .message | has_code("unexpected_cfgs"))
         | not
       )
     and (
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
     )' <"$json_file"); then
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

# Evaluates whether a test-profile compiler JSON stream proves `$target_name`
# actually compiled AND contains ZERO `unexpected_cfgs` diagnostics across all
# levels and targets.
# Returns:
#   0: clean (`$target_name` compiled under test profile, zero unexpected_cfgs)
#   1: one or more unexpected_cfgs diagnostics detected
#   2: missing target compilation proof, or jq/tool/parse/I/O error
eval_no_unexpected_cfgs_json() {
  local target_name=$1 json_file=$2
  local jq_out='' jq_rc=0

  if [[ ! -f $json_file || ! -r $json_file ]]; then
    printf 'error: cannot read compiler JSON file %s\n' "$json_file" >&2
    return 2
  fi

  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  if jq_out=$("$JQ_BIN" -sr \
    --arg target_name "$target_name" \
    'def has_code($c):
       ((.code.code // "") == $c)
       or any((.children // [])[]; has_code($c));
     [ .[] | select(.reason == "compiler-message") ] as $messages
     | if any($messages[]; .message | has_code("unexpected_cfgs")) then
         "unexpected_cfgs"
       elif any(.[];
         (.reason == "compiler-message" and (.target.name // "") == $target_name)
         or (.reason == "compiler-artifact" and (.target.name // "") == $target_name and (.profile.test == true))
       ) then
         "ok"
       else
         "missing_target"
       end' <"$json_file"); then
    jq_rc=0
  else
    jq_rc=$?
  fi

  jq_out=${jq_out%$'\r'}

  if ((jq_rc == 0)); then
    case "$jq_out" in
      ok)
        return 0
        ;;
      unexpected_cfgs)
        return 1
        ;;
      missing_target)
        printf 'error: test-profile JSON %s did not contain compiler diagnostics or test artifact for target %s\n' \
          "$json_file" "$target_name" >&2
        return 2
        ;;
    esac
  fi

  printf 'error: jq unexpected_cfgs check failed on %s (exit %s)\n' "$json_file" "$jq_rc" >&2
  return 2
}

# Evaluates whether a compiler JSON stream contains an error-level
# `unexpected_cfgs` diagnostic for the exact target name.
# Returns:
#   0: matched (jq exited 0 and emitted "true")
#   1: clean non-match on valid JSON (jq exited 1 and emitted "false")
#   2: jq/tool/parse/I/O error (diagnostic written to stderr)
eval_unexpected_cfgs_json() {
  local target_name=$1 json_file=$2
  local jq_out='' jq_rc=0

  if [[ ! -f $json_file || ! -r $json_file ]]; then
    printf 'error: cannot read compiler JSON file %s\n' "$json_file" >&2
    return 2
  fi

  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  if jq_out=$("$JQ_BIN" -es \
    --arg target_name "$target_name" \
    '[ .[]
       | select(.reason == "compiler-message")
       | select((.target.name // "") == $target_name)
       | select(.message.level == "error")
       | select((.message.code.code // "") == "unexpected_cfgs")
     ] | length > 0' <"$json_file"); then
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

  printf 'error: jq unexpected_cfgs grader failed on %s (exit %s)\n' "$json_file" "$jq_rc" >&2
  return 2
}

check_unexpected_cfgs_json_file() {
  local target_name=$1 json_file=$2
  local rc=0

  if eval_unexpected_cfgs_json "$target_name" "$json_file"; then
    return 0
  else
    rc=$?
  fi

  if ((rc == 1)); then
    printf 'error: target %s did not emit an error-level unexpected_cfgs diagnostic in %s\n' \
      "$target_name" "$json_file" >&2
    return 1
  fi

  printf 'error: target %s unexpected_cfgs gate check failed with grader error (%s) on %s\n' \
    "$target_name" "$rc" "$json_file" >&2
  return 2
}

grade_json_file() {
  local source_file=$1 target_name=$2 rel_file=$3 probe=$4
  local expected_code=$5 expected_text=$6 json_file=$7
  local forbid_text=${8:-} marker_kind=${9:-TARGET}
  local marker_line=0 rc=0

  validate_probe_name "$probe" || return 2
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
#   2: invalid probe name, source/marker error (including coincident ACTUAL == TARGET), or jq/parse/I/O error
grade_decoy_json_file() {
  local source_file=$1 target_name=$2 rel_file=$3 probe=$4
  local expected_code=$5 expected_text=$6 json_file=$7
  local marker_line=0 actual_line=0 target_line=0 rc=0

  validate_probe_name "$probe" || return 2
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

# Normalizes a path by canonicalizing its parent directory via `pwd -P` while
# preserving its basename (matching symlinked `.rs` module names recorded by rustc).
canonicalize_path_preserving_basename() {
  local raw_path=$1 base_dir=$2
  local candidate=$raw_path dir='' name='' canon_dir=''

  if [[ $candidate != /* ]]; then
    if [[ -n $base_dir && (-e "$base_dir/$candidate" || -L "$base_dir/$candidate") ]]; then
      candidate="$base_dir/$candidate"
    elif [[ -e $candidate || -L $candidate ]]; then
      candidate="$(pwd -P)/$candidate"
    elif [[ -n $base_dir ]]; then
      candidate="$base_dir/$candidate"
    fi
  fi

  name=${candidate##*/}
  if [[ $candidate == */* ]]; then
    dir=${candidate%/*}
    [[ -z $dir ]] && dir=/
  else
    dir=.
  fi

  if [[ ! -d $dir ]]; then
    return 1
  fi
  canon_dir=$(cd -- "$dir" && pwd -P) || return 1
  if [[ $canon_dir == / ]]; then
    canonical_path="/$name"
  else
    canonical_path="$canon_dir/$name"
  fi
}

# Extracts dependency file paths from one rustc/cargo `.d` (dep-info) file.
# Handles CRLF, backslash line continuations, and escaped spaces/hashes/dollars.
# Emits one `dep:<path>` line per unique dependency; returns 2 on I/O or jq error.
extract_dep_info_paths() {
  local dep_file=$1
  # shellcheck disable=SC2016 # jq bindings inside single-quoted filter
  local jq_filter='
    gsub("\\r\\n"; "\n")
    | gsub("\\\\\\n"; " ")
    | split("\n")
    | map(
        select(test(":[ \\t]+"))
        | sub("^.+?:[ \\t]+"; "")
        | [ match("(?:\\\\[ #]|[^ \\t])+"; "g")
            | .string
            | gsub("\\\\ "; " ")
            | gsub("\\\\#"; "#")
            | gsub("\\$\\$"; "$")
          ]
      )
    | add // []
    | unique
    | map("dep:" + .)
    | .[]
  '

  if [[ ! -f $dep_file || ! -r $dep_file ]]; then
    printf 'error: cannot read dep-info file %s\n' "$dep_file" >&2
    return 2
  fi

  local jq_rc=0
  if "$JQ_BIN" -Rsr "$jq_filter" <"$dep_file"; then
    jq_rc=0
  else
    jq_rc=$?
  fi
  if ((jq_rc != 0)); then
    printf 'error: jq dep-info parser failed on %s (exit %s)\n' "$dep_file" "$jq_rc" >&2
    return 2
  fi
}

# Verifies that every `*.rs` file under `<src_dir>` appears in the union of
# compiler inputs recorded across one or more `rustc`/`cargo` `.d` dep-info files.
# Returns:
#   0: every `*.rs` file under `<src_dir>` was compiled
#   1: one or more unlinked `*.rs` files were not compiled (named on stderr)
#   2: missing/unreadable/empty `<src_dir>` or dep-info file, discovery, or jq error
check_source_inventory() {
  local src_dir=$1
  shift
  if (($# < 1)); then
    printf 'error: at least one dep-info file is required for %s\n' "$src_dir" >&2
    return 2
  fi

  if [[ ! -d $src_dir || ! -r $src_dir || ! -x $src_dir ]]; then
    printf 'error: cannot read source directory %s\n' "$src_dir" >&2
    return 2
  fi

  local canon_src_dir='' crate_dir='' dep_file='' extracted='' line='' dep=''
  local compiled_paths=$'\n' canonical_path='' list_file='' file=''
  local -a src_files=()
  local missing=0 i=0 j=0 key_path=''

  canon_src_dir=$(cd -- "$src_dir" && pwd -P) || return 2
  crate_dir=${canon_src_dir%/*}
  [[ -z $crate_dir ]] && crate_dir=/

  for dep_file in "$@"; do
    if ! extracted=$(extract_dep_info_paths "$dep_file"); then
      return 2
    fi
    if [[ -z $extracted ]]; then
      printf 'error: dep-info file %s contains no compiler dependencies\n' "$dep_file" >&2
      return 2
    fi
    while IFS= read -r line; do
      line=${line%$'\r'}
      if [[ $line != dep:* ]]; then
        printf 'error: unexpected dep-info parser output for %s: %s\n' "$dep_file" "$line" >&2
        return 2
      fi
      dep=${line#dep:}
      if canonicalize_path_preserving_basename "$dep" "$crate_dir"; then
        if [[ $compiled_paths != *$'\n'"$canonical_path"$'\n'* ]]; then
          compiled_paths+="${canonical_path}"$'\n'
        fi
      fi
    done <<<"$extracted"
  done

  list_file=$(mktemp "${temporary:-${TMPDIR:-/tmp}}/frost-src-inventory.XXXXXX") || return 2
  if ! find "$canon_src_dir" \( -type f -o -type l \) -name '*.rs' -print0 >"$list_file"; then
    rm -f -- "$list_file"
    printf 'error: failed to discover Rust source files under %s\n' "$src_dir" >&2
    return 2
  fi
  while IFS= read -r -d '' file; do
    src_files+=("$file")
  done <"$list_file"
  rm -f -- "$list_file"

  if ((${#src_files[@]} == 0)); then
    printf 'error: no Rust source files (*.rs) found under %s\n' "$src_dir" >&2
    return 2
  fi

  for ((i = 1; i < ${#src_files[@]}; i++)); do
    key_path=${src_files[i]}
    j=$((i - 1))
    while ((j >= 0)) && [[ ${src_files[j]} > $key_path ]]; do
      src_files[j + 1]=${src_files[j]}
      j=$((j - 1))
    done
    src_files[j + 1]=$key_path
  done

  for file in "${src_files[@]}"; do
    if [[ ! -f $file || ! -r $file ]]; then
      printf 'error: cannot read Rust source file %s\n' "$file" >&2
      return 2
    fi
    if ! canonicalize_path_preserving_basename "$file" "$crate_dir"; then
      printf 'error: cannot canonicalize Rust source file %s\n' "$file" >&2
      return 2
    fi
    if [[ $compiled_paths != *$'\n'"$canonical_path"$'\n'* ]]; then
      printf 'error: unlinked Rust source file %s under %s was not compiled in dep-info\n' \
        "$canonical_path" "$src_dir" >&2
      missing=1
    fi
  done

  if ((missing != 0)); then
    return 1
  fi
  return 0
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

if [[ ${1:-} == --check-unexpected-cfgs-json ]]; then
  if (($# != 3)); then
    printf 'Usage: %s --check-unexpected-cfgs-json <target> <json>\n' "$0" >&2
    exit 2
  fi
  check_unexpected_cfgs_json_file "$2" "$3"
  exit $?
fi

if [[ ${1:-} == --check-source-inventory ]]; then
  if (($# < 3)); then
    printf 'Usage: %s --check-source-inventory <src-dir> <dep-info-file...>\n' "$0" >&2
    exit 2
  fi
  shift
  check_source_inventory "$@"
  exit $?
fi

if [[ ${1:-} == --validate-probe-name ]]; then
  if (($# != 2)); then
    printf 'Usage: %s --validate-probe-name <probe>\n' "$0" >&2
    exit 2
  fi
  validate_probe_name "$2"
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

domain_manifest="$root/crates/frost-collections/verification/domain-downstream/Cargo.toml"
domain_src_dir="$root/crates/frost-collections/verification/domain-downstream/src"
domain_source="$domain_src_dir/lib.rs"
domain_target="frost_domain_downstream"
int_manifest="$root/crates/frost-collections/verification/int-key-downstream/Cargo.toml"
int_src_dir="$root/crates/frost-collections/verification/int-key-downstream/src"
int_source="$int_src_dir/lib.rs"
int_target="frost_int_downstream"
profile_manifest="$root/crates/frost-collections/verification/profile-downstream/Cargo.toml"
profile_src_dir="$root/crates/frost-collections/verification/profile-downstream/src"
profile_source="$profile_src_dir/lib.rs"
profile_target="frost_profile_downstream"
exotic_manifest="$root/crates/frost-collections/verification/exotic-downstream/Cargo.toml"
exotic_src_dir="$root/crates/frost-collections/verification/exotic-downstream/src"
exotic_source="$exotic_src_dir/lib.rs"
exotic_target="frost_exotic_downstream"

sched_target=()
sched_profile=()
sched_probe=()
sched_code=()
sched_needle=()
sched_mode=()
sched_forbid=()

domain_expected_probes=''
int_expected_probes=''
profile_expected_probes=''
exotic_expected_probes=''

schedule_probe() {
  local target_name=$1 profile=$2 probe=$3 code=$4 needle=$5 mode=$6 forbid=${7:-}
  validate_probe_name "$probe" || return 2

  sched_target+=("$target_name")
  sched_profile+=("$profile")
  sched_probe+=("$probe")
  sched_code+=("$code")
  sched_needle+=("$needle")
  sched_mode+=("$mode")
  sched_forbid+=("$forbid")

  case "$target_name" in
    "$domain_target")
      if [[ $'\n'"$domain_expected_probes"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
        domain_expected_probes+="${domain_expected_probes:+$'\n'}${probe}"
      fi
      ;;
    "$int_target")
      if [[ $'\n'"$int_expected_probes"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
        int_expected_probes+="${int_expected_probes:+$'\n'}${probe}"
      fi
      ;;
    "$profile_target")
      if [[ $'\n'"$profile_expected_probes"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
        profile_expected_probes+="${profile_expected_probes:+$'\n'}${probe}"
      fi
      ;;
    "$exotic_target")
      if [[ $'\n'"$exotic_expected_probes"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
        exotic_expected_probes+="${exotic_expected_probes:+$'\n'}${probe}"
      fi
      ;;
    *)
      printf 'error: unknown scheduled target %s\n' "$target_name" >&2
      return 2
      ;;
  esac
}

# Checks the resolved normal-dependency graph of one downstream crate.
# `<feature>` is one feature name (built with `--no-default-features`), or
# `default` for the manifest's own default feature set. `<forbidden_pkgs>` is a
# space-separated list and may be empty.
verify_isolated_dep_graph() {
  local manifest=$1 target_name=$2 feature=$3 required_pkg=$4 forbidden_pkgs=$5
  local tree_file="$temporary/dep_graph_${target_name}_${feature}.txt"
  local err_file="$temporary/dep_graph_${target_name}_${feature}.stderr"
  local status=0 line='' pkg='' req_seen=0 forbidden=''
  local -a cmd=("$CARGO_BIN" tree --color never --manifest-path "$manifest")

  if [[ $feature != default ]]; then
    cmd+=(--no-default-features --features "$feature")
  fi
  cmd+=(-e "normal,no-proc-macro" --prefix none -f '{p}' --locked)

  if CARGO_TERM_COLOR=never "${cmd[@]}" >"$tree_file" 2>"$err_file"; then
    status=0
  else
    status=$?
  fi

  if ((status != 0)); then
    printf 'error: cargo tree failed for %s (%s)\n' "$target_name" "$feature" >&2
    if [[ -s $err_file ]]; then
      cat -- "$err_file" >&2
    fi
    return "$status"
  fi

  if [[ ! -s $tree_file ]]; then
    printf 'error: cargo tree returned no packages for %s (%s)\n' "$target_name" "$feature" >&2
    return 1
  fi

  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    [[ -z $line ]] && continue
    pkg=${line%% *}
    if [[ $pkg == "$required_pkg" ]]; then
      req_seen=1
    fi
    for forbidden in $forbidden_pkgs; do
      if [[ $pkg == "$forbidden" ]]; then
        printf 'error: isolated %s (%s) unexpectedly depends on forbidden package %s\n' \
          "$target_name" "$feature" "$forbidden" >&2
        return 1
      fi
    done
  done <"$tree_file"

  if ((req_seen == 0)); then
    printf 'error: isolated %s (%s) missing required package %s in dependency graph\n' \
      "$target_name" "$feature" "$required_pkg" >&2
    return 1
  fi

  dep_graph_checks=$((dep_graph_checks + 1))
}

verify_unexpected_cfgs_gate() {
  local manifest=$1 target_name=$2 profile=$3
  local out_file="$temporary/unexpected_cfgs_${target_name}_${profile}.json"
  local err_file="$temporary/unexpected_cfgs_${target_name}_${profile}.stderr"
  local status=0 rc=0

  case "$profile" in
    default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="" "$CARGO_BIN" check \
        --manifest-path "$manifest" --lib --locked --message-format=json \
        >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    no-default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="" "$CARGO_BIN" check \
        --manifest-path "$manifest" --lib --no-default-features --locked --message-format=json \
        >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    all)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="" "$CARGO_BIN" check \
        --manifest-path "$manifest" --lib --all-features --locked --message-format=json \
        >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac

  if ((status == 0)); then
    printf 'error: unexpected_cfgs anti-vacuity gate for %s (%s) unexpectedly compiled with empty allowlist\n' \
      "$target_name" "$profile" >&2
    if [[ -s $err_file ]]; then
      cat -- "$err_file" >&2
    fi
    return 1
  fi

  if check_unexpected_cfgs_json_file "$target_name" "$out_file"; then
    rc=0
  else
    rc=$?
  fi
  if ((rc != 0)); then
    if [[ -s $err_file ]]; then
      cat -- "$err_file" >&2
    fi
    return "$rc"
  fi
  unexpected_cfgs_gates=$((unexpected_cfgs_gates + 1))
}

emit_profile_dep_info() {
  local manifest=$1 target_name=$2 profile=$3 cargo_profile=$4 expected_probes=$5 dep_file=$6
  local safe_profile=${profile//,/_}
  local log_file="$temporary/dep_info_${target_name}_${safe_profile}_${cargo_profile}.log"
  local status=0
  local -a cmd=("$CARGO_BIN" rustc --manifest-path "$manifest")

  if [[ $cargo_profile == test ]]; then
    cmd+=(--profile test)
  fi
  cmd+=(--lib)
  case "$profile" in
    default) ;;
    no-default) cmd+=(--no-default-features) ;;
    all) cmd+=(--all-features) ;;
    alloc | std | int-set | interval | alloc,jiff-0_2 | alloc,time-0_3 | alloc,serde-1 | alloc,int-set | alloc,interval | arc-swap-1 | roaring-0_12 | prefix | mphf | succinct | lpm | filter)
      cmd+=(--no-default-features --features "$profile")
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac
  cmd+=(--locked -- "--emit=dep-info=$dep_file")

  if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "${cmd[@]}" >"$log_file" 2>&1; then
    status=0
  else
    status=$?
  fi

  if ((status != 0)); then
    printf 'error: failed to emit dep-info for %s (%s:%s)\n' "$target_name" "$profile" "$cargo_profile" >&2
    if [[ -s $log_file ]]; then
      cat -- "$log_file" >&2
    fi
    return "$status"
  fi
}

run_positive_sibling() {
  local manifest=$1 target_name=$2 profile=$3 expected_probes=$4
  local safe_profile=${profile//,/_}
  local log_file="$temporary/positive_${target_name}_${safe_profile}.log"
  local status=0

  case "$profile" in
    default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" test \
        --manifest-path "$manifest" --lib --locked >"$log_file" 2>&1; then
        status=0
      else
        status=$?
      fi
      ;;
    no-default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" test \
        --manifest-path "$manifest" --lib --no-default-features --locked >"$log_file" 2>&1; then
        status=0
      else
        status=$?
      fi
      ;;
    all)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" test \
        --manifest-path "$manifest" --lib --all-features --locked >"$log_file" 2>&1; then
        status=0
      else
        status=$?
      fi
      ;;
    alloc | std | int-set | interval | alloc,jiff-0_2 | alloc,time-0_3 | alloc,serde-1 | alloc,int-set | alloc,interval | arc-swap-1 | roaring-0_12 | prefix | mphf | succinct | lpm | filter)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" test \
        --manifest-path "$manifest" --lib --no-default-features --features "$profile" --locked >"$log_file" 2>&1; then
        status=0
      else
        status=$?
      fi
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac

  if ((status != 0)); then
    printf 'error: positive sibling tests failed for %s (%s)\n' "$target_name" "$profile" >&2
    if [[ -s $log_file ]]; then
      cat -- "$log_file" >&2
    fi
    return "$status"
  fi
  positive_runs=$((positive_runs + 1))
}

run_negative_probe() {
  local manifest=$1 source_file=$2 target_name=$3 rel_file=$4
  local profile=$5 probe=$6 code=$7 needle=$8 expect_mode=$9
  local forbid_text=${10:-} expected_probes=${11:-}
  local safe_profile=${profile//,/_}
  local out_file="$temporary/${target_name}_${probe}_${safe_profile}.json"
  local err_file="$temporary/${target_name}_${probe}_${safe_profile}.stderr"
  local test_out_file="$temporary/${target_name}_${probe}_${safe_profile}_test.json"
  local test_err_file="$temporary/${target_name}_${probe}_${safe_profile}_test.stderr"
  local cfg_arg="frost_compile_fail_probe=\"$probe\""
  local status=0 rc=0

  case "$profile" in
    default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --lib --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    no-default)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --lib --no-default-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    all)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --lib --all-features --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    alloc | std | int-set | interval | alloc,jiff-0_2 | alloc,time-0_3 | alloc,serde-1 | alloc,int-set | alloc,interval | arc-swap-1 | roaring-0_12 | prefix | mphf | succinct | lpm | filter)
      if FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --lib --no-default-features --features "$profile" --locked --message-format=json \
        -- --cfg "$cfg_arg" >"$out_file" 2>"$err_file"; then
        status=0
      else
        status=$?
      fi
      ;;
    *)
      printf 'error: unknown feature profile %s\n' "$profile" >&2
      return 2
      ;;
  esac

  if ((status == 0)); then
    printf 'error: negative probe %s (%s:%s) unexpectedly compiled\n' "$probe" "$target_name" "$profile" >&2
    if [[ -s $err_file ]]; then
      cat -- "$err_file" >&2
    fi
    return 1
  fi

  # Also check test-mode (`--profile test`, metadata-only) under the active
  # scheduled probe so unscheduled probes nested under
  # `#[cfg(all(test, frost_compile_fail_probe = "<probe>"))]` cannot hide.
  case "$profile" in
    default)
      FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --profile test --lib --locked --message-format=json \
        -- --emit=metadata --cfg "$cfg_arg" >"$test_out_file" 2>"$test_err_file" || true
      ;;
    no-default)
      FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --profile test --lib --no-default-features --locked --message-format=json \
        -- --emit=metadata --cfg "$cfg_arg" >"$test_out_file" 2>"$test_err_file" || true
      ;;
    all)
      FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --profile test --lib --all-features --locked --message-format=json \
        -- --emit=metadata --cfg "$cfg_arg" >"$test_out_file" 2>"$test_err_file" || true
      ;;
    alloc | std | int-set | interval | alloc,jiff-0_2 | alloc,time-0_3 | alloc,serde-1 | alloc,int-set | alloc,interval | arc-swap-1 | roaring-0_12 | prefix | mphf | succinct | lpm | filter)
      FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_probes" "$CARGO_BIN" rustc \
        --manifest-path "$manifest" --profile test --lib --no-default-features --features "$profile" --locked --message-format=json \
        -- --emit=metadata --cfg "$cfg_arg" >"$test_out_file" 2>"$test_err_file" || true
      ;;
  esac

  if [[ ! -s $test_out_file ]]; then
    printf 'error: probe %s (%s:%s) test-profile check produced no JSON output\n' \
      "$probe" "$target_name" "$profile" >&2
    if [[ -s $test_err_file ]]; then
      cat -- "$test_err_file" >&2
    fi
    return 2
  fi

  if eval_no_unexpected_cfgs_json "$target_name" "$test_out_file"; then
    rc=0
  else
    rc=$?
  fi
  if ((rc == 1)); then
    printf 'error: probe %s (%s:%s) emitted unexpected_cfgs under test profile\n' \
      "$probe" "$target_name" "$profile" >&2
    if [[ -s $test_err_file ]]; then
      cat -- "$test_err_file" >&2
    fi
    return 1
  elif ((rc != 0)); then
    printf 'error: probe %s (%s:%s) test-profile unexpected_cfgs check failed (grader error %s)\n' \
      "$probe" "$target_name" "$profile" "$rc" >&2
    if [[ -s $test_err_file ]]; then
      cat -- "$test_err_file" >&2
    fi
    return 2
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
        cat -- "$err_file" >&2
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
      cat -- "$err_file" >&2
    fi
    return "$rc"
  fi
  if [[ $exercised_probes != *$'\n'"${target_name}:${probe}"$'\n'* ]]; then
    unique_probes=$((unique_probes + 1))
    exercised_probes+="${target_name}:${probe}"$'\n'
  fi
}

# 0. Declarative probe schedule (single source of truth for both probe
#    execution and the per-target `FROST_COMPILE_FAIL_EXPECTED_PROBES` allowlist
#    enforced by each crate's `build.rs` + `[lints.rust] unexpected_cfgs = "forbid"`).
for profile in no-default all; do
  # Each privacy needle names the missing segment and its parent module, so a
  # failure deeper in a reachable `__private` or `sealed` module cannot pass.
  schedule_probe "$domain_target" "$profile" e0433_private_path E0433 "\`__private\` in \`domain\`" accept
  schedule_probe "$domain_target" "$profile" e0433_traits_private_path E0433 "\`__private\` in \`traits\`" accept
  schedule_probe "$domain_target" "$profile" e0433_sealed_path E0433 "\`sealed\` in \`domain\`" accept
  schedule_probe "$domain_target" "$profile" e0603_traits_sealed_path E0603 "module \`sealed\` is private" accept
  schedule_probe "$domain_target" "$profile" e0433_region_private_path E0433 "\`__private\` in \`region\`" accept
  schedule_probe "$domain_target" "$profile" e0433_region_sealed_path E0433 "\`sealed\` in \`region\`" accept
  schedule_probe "$domain_target" "$profile" e0277_local_continuum_extensional E0277 "ExtensionalDomain" accept
  schedule_probe "$domain_target" "$profile" e0119_manual_extensional E0119 "ExtensionalDomain" accept
  schedule_probe "$domain_target" "$profile" e0277_continuum_is_subset E0277 "ExtensionalDomain" accept
  schedule_probe "$domain_target" "$profile" e0369_continuum_eq E0369 "Interval<LocalContinuum>" accept
  schedule_probe "$domain_target" "$profile" e0277_lower_end_evil E0277 "LowerEnd" accept
  schedule_probe "$domain_target" "$profile" e0277_upper_end_evil E0277 "UpperEnd" accept
  schedule_probe "$domain_target" "$profile" e0277_density_for_evil E0277 "DensityFor" accept
  schedule_probe "$domain_target" "$profile" e0271_dense_discrete E0271 "Discrete" accept
  schedule_probe "$domain_target" "$profile" e0277_dense_covered E0277 "CoveredDomain" accept
  schedule_probe "$domain_target" "$profile" e0277_snowflake_interval_key E0277 "IntervalKey" accept
  schedule_probe "$domain_target" "$profile" e0277_big_rational_word_codec E0277 "WordCodec" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_order_only_word_codec E0277 "WordCodec" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_dense_ordered E0277 "OrderedDomain" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_unit_u128_bounded E0277 "BoundedCardinality" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_u128_unit_bounded E0277 "BoundedCardinality" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_u64_u64_bounded E0277 "BoundedCardinality" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_nz128_nz128_ranked E0277 "Ranked" accept
  schedule_probe "$domain_target" "$profile" e0277_lex_u128_u128_ranked E0277 "Ranked" accept
  schedule_probe "$domain_target" "$profile" e0271_mychar_cover_preserving E0271 "CoverSpec" accept
  schedule_probe "$domain_target" "$profile" e0271_myu128_bounded_cardinality E0271 "BoundedSpec" accept
  schedule_probe "$domain_target" "$profile" e0271_full_u128_count E0271 "BoundedSpec" accept
  schedule_probe "$domain_target" "$profile" e0046_incomplete_domain_query E0046 "is_cover_query" accept
  schedule_probe "$domain_target" "$profile" e0080_bounded_domain_inverted_range E0080 \
    "bounded_domain! lower bound must be <= upper bound" accept "recursion limit"
  schedule_probe "$domain_target" "$profile" bounded_domain_bad_syntax "" \
    "invalid \`bounded_domain!\` syntax" accept "recursion limit"
done

schedule_probe "$domain_target" all e0277_std_system_time_is_subset E0277 "ExtensionalDomain" accept
schedule_probe "$domain_target" all e0369_std_instant_eq E0369 "Interval<Instant>" accept

schedule_probe "$int_target" default e0308_distinct_domains E0308 "OrderId" accept
schedule_probe "$int_target" default e0119_manual_int_key E0119 "IntKey" accept
schedule_probe "$int_target" default e0277_snowflake_interval_key E0277 "IntervalKey" accept
schedule_probe "$int_target" default e0277_big_rational_int_key E0277 "IntKey" accept
schedule_probe "$int_target" default e0277_big_rational_interval_key E0277 "IntervalKey" accept
schedule_probe "$int_target" default e0277_tick_u128_int_key E0277 "IntWord" accept
# Roaring isolation: `int-set` alone exposes no public Roaring path. The
# `roaring-0_12` positive sibling run below compiles both paths.
schedule_probe "$int_target" default e0433_backend_roaring_without_feature E0433 "\`roaring\` in \`backend\`" accept
schedule_probe "$int_target" default e0432_roaring_adapter_without_feature E0432 "RoaringBitmapAdapter" accept

for profile in int-set all; do
  schedule_probe "$profile_target" "$profile" e0277_encoded_map_not_send E0277 "cannot be sent between threads safely" accept
  schedule_probe "$profile_target" "$profile" e0277_encoded_multimap_not_send E0277 "cannot be sent between threads safely" accept
  schedule_probe "$profile_target" "$profile" e0277_encoded_set_multimap_not_send E0277 "cannot be sent between threads safely" accept
  schedule_probe "$profile_target" "$profile" e0277_encoded_bag_not_send E0277 "cannot be sent between threads safely" accept
  schedule_probe "$profile_target" "$profile" e0277_encoded_bimap_not_send E0277 "cannot be sent between threads safely" accept
done

schedule_probe "$profile_target" all e0277_mutable_set_encoded E0277 "fallible freeze plan" accept
schedule_probe "$profile_target" all e0277_mutable_map_encoded E0277 "fallible freeze plan" accept
schedule_probe "$profile_target" all e0277_mutable_bag_encoded E0277 "fallible freeze plan" accept
schedule_probe "$profile_target" all e0277_mutable_multimap_encoded E0277 "fallible freeze plan" accept
schedule_probe "$profile_target" all e0277_mutable_set_multimap_encoded E0277 "fallible freeze plan" accept
schedule_probe "$profile_target" all e0119_forge_hashed_set_profile E0119 "SetProfile<LocalKey>" accept
schedule_probe "$profile_target" all e0119_forge_stored_set_profile E0119 "SetProfile<LocalKey>" accept
schedule_probe "$profile_target" all e0277_forge_encoded_set_profile E0277 "sealed::SetProfile" accept
schedule_probe "$profile_target" all e0277_forge_encoded_mutable_set_profile E0277 "sealed::MutableSetProfile" accept
schedule_probe "$profile_target" all e0277_forge_local_marker_set_profile E0277 "sealed::SetProfile" accept
schedule_probe "$profile_target" all e0277_forge_intervals_set_profile E0277 "sealed::SetProfile" accept
# Facade privacy matrix: the `__private` and `sealed` paths of the facade root
# and of every facade module, which together re-export all nine packages.
schedule_probe "$profile_target" all e0433_root_private E0433 "\`__private\` in \`frost\`" accept
schedule_probe "$profile_target" all e0433_root_sealed E0433 "\`sealed\` in \`frost\`" accept
for module in read write plan iter prelude adapters backend adaptive mutable \
  profile family bimap concurrent integer interval; do
  schedule_probe "$profile_target" all "e0433_${module}_private" E0433 "\`__private\` in \`${module}\`" accept
  schedule_probe "$profile_target" all "e0433_${module}_sealed" E0433 "\`sealed\` in \`${module}\`" accept
done
# Without facade `alloc`, `frost::iter` is the core module, not the stored one.
schedule_probe "$profile_target" int-set e0433_iter_private E0433 "\`__private\` in \`iter\`" accept
schedule_probe "$profile_target" int-set e0433_iter_sealed E0433 "\`sealed\` in \`iter\`" accept
# `frost-buf` has no facade module, and a facade-only crate links none of the
# eight internal packages, so their real `__private` modules stay out of reach.
schedule_probe "$profile_target" all e0433_buf_facade_path E0433 "\`buf\` in \`frost\`" accept
for crate in domain buf core stored adapters integer interval concurrent; do
  schedule_probe "$profile_target" all "e0433_${crate}_crate_unlinked" E0433 "crate \`frost_${crate}\`" accept
done
schedule_probe "$profile_target" all e0603_bimap_side_build E0603 "BimapSideBuild" accept
schedule_probe "$profile_target" all e0603_borrowed_bimap_side E0603 "BorrowedBimapSide" accept
# Private imports of the seal module inside re-exported submodules, and
# crate-private `frost-interval` modules omitted by the explicit `frost::interval` facade.
schedule_probe "$profile_target" all e0603_adapters_serde_sealed E0603 "module \`sealed\` is private" accept
schedule_probe "$profile_target" all e0603_interval_region_sealed E0603 "module \`sealed\` is private" accept
schedule_probe "$profile_target" all e0603_interval_profile_sealed E0603 "module \`sealed\` is private" accept
schedule_probe "$profile_target" all e0603_interval_overlap_tree_sealed E0603 "module \`sealed\` is private" accept
schedule_probe "$profile_target" all e0432_interval_kernel E0432 "frost::interval::kernel" accept
schedule_probe "$profile_target" all e0432_interval_tree E0432 "frost::interval::tree" accept
schedule_probe "$profile_target" all e0277_hashed_frozen_list E0277 "Inline" accept
schedule_probe "$profile_target" all e0277_intervals_bag E0277 "interval profiles do not provide bags" accept
schedule_probe "$profile_target" all e0277_intervals_multimap E0277 "FrozenIntervalTree" accept
schedule_probe "$profile_target" all e0277_intervals_set_multimap E0277 "FrozenIntervalTree" accept
schedule_probe "$profile_target" all e0277_intervals_bimap E0277 "interval profiles do not provide bimap sides" accept
schedule_probe "$profile_target" interval e0277_mutable_interval_tree_snapshot E0277 "SnapshotValue" accept
schedule_probe "$profile_target" all e0277_mutable_interval_tree_snapshot E0277 "SnapshotValue" accept
# `SnapshotStore<F>` admission: unnormalized, mutable, live concurrent and
# wrapped mutable values are rejected by the `F: SnapshotValue` struct bound.
for rejected in raw_interval_map mutable_set mutable_map interval_set interval_map interval_tree \
  dashmap scc_hash_map skip_map tuple_wrapped_mutable local_wrapper \
  product_region_mutable scoped_mutable product_set_mutable; do
  schedule_probe "$profile_target" all "e0277_snapshot_store_${rejected}" E0277 \
    "cannot be published in \`SnapshotStore\`" accept
done
schedule_probe "$profile_target" all e0277_snapshot_store_frozen_dashmap E0277 \
  "is not an audited \`Eligible\` backend" accept
# The same rejections with `arc-swap-1` alone, for the types that need no
# other feature.
for rejected in mutable_set mutable_map tuple_wrapped_mutable local_wrapper product_region_mutable; do
  schedule_probe "$profile_target" arc-swap-1 "e0277_snapshot_store_${rejected}" E0277 \
    "cannot be published in \`SnapshotStore\`" accept
done
# Facade-only seal forgery: a downstream type cannot implement the snapshot
# traits, because their compiler-private supertraits are out of reach.
schedule_probe "$profile_target" all e0277_forge_snapshot_value E0277 "sealed::SnapshotValue" accept
schedule_probe "$profile_target" int-set e0277_forge_snapshot_value E0277 "sealed::SnapshotValue" accept
schedule_probe "$profile_target" all e0277_forge_concurrent_snapshot_value E0277 "sealed::SnapshotValue" accept
schedule_probe "$profile_target" arc-swap-1 e0277_forge_concurrent_snapshot_value E0277 "sealed::SnapshotValue" accept
schedule_probe "$profile_target" all e0277_forge_snapshot_bimap_side E0277 "sealed::SnapshotBimapSide" accept
schedule_probe "$profile_target" all e0277_forge_eligible E0277 "sealed::Eligible" accept
schedule_probe "$profile_target" all e0117_orphan_foreign_profile E0117 "only traits defined in the current crate" accept
schedule_probe "$profile_target" all e0210_orphan_uncovered_param E0210 "must be covered by another type" accept
schedule_probe "$profile_target" alloc e0432_hashed_alloc_only E0432 "Hashed" accept
schedule_probe "$profile_target" int-set e0432_stored_alias_without_alloc E0432 "FrozenSet" accept
schedule_probe "$profile_target" interval e0432_stored_alias_without_alloc E0432 "FrozenSet" accept

# E5 exotic frozen-only structures, through the facade only.
# Frozen-only firewalls: no `Mutable*` family alias resolves for `Prefix`,
# `Mphf` or `EliasFano`.
for exotic in prefix mphf elias_fano; do
  for family in set map bag multimap set_multimap; do
    schedule_probe "$exotic_target" all "e0277_mutable_${family}_${exotic}" E0277 "fallible freeze plan" accept
  done
done
# LPM firewall: the tables answer network-prefix queries, never address
# queries, through the generic read traits, with and without facade `alloc`.
for profile in lpm all; do
  for table in map set; do
    for family in 4 6; do
      schedule_probe "$exotic_target" "$profile" "e0277_lpm_${table}_set_contains_ipv${family}_addr" E0277 \
        "SetContains<Ipv${family}Addr>" accept
      schedule_probe "$exotic_target" "$profile" "e0277_lpm_${table}_value_ref_ipv${family}_addr" E0277 \
        "ValueRef<Ipv${family}Addr>" accept
    done
  done
done
# Option A: an LPM table is never a profile marker of a family alias.
for table in map set; do
  schedule_probe "$exotic_target" all "e0277_lpm_${table}_set_profile_marker" E0277 "is not a set profile" accept
  schedule_probe "$exotic_target" all "e0277_lpm_${table}_map_profile_marker" E0277 "is not a map profile" accept
done
# `SnapshotStore<F>` admission: mutable and non-`SnapshotValue` values.
for rejected in mutable_set vec_of_prefix_sets local_wrapper mphf_tuple option_elias_fano \
  lpm_rules ipv4_net; do
  schedule_probe "$exotic_target" all "e0277_snapshot_store_${rejected}" E0277 \
    "cannot be published in \`SnapshotStore\`" accept
done
schedule_probe "$exotic_target" all e0277_forge_snapshot_value E0277 "sealed::SnapshotValue" accept
schedule_probe "$exotic_target" prefix e0277_forge_snapshot_value E0277 "sealed::SnapshotValue" accept
# Privacy: each exotic module, alone and with every feature, hides its
# `__private` and `sealed` paths, and the facade links no exotic package by name.
schedule_probe "$exotic_target" all e0433_root_private E0433 "\`__private\` in \`frost\`" accept
schedule_probe "$exotic_target" all e0433_root_sealed E0433 "\`sealed\` in \`frost\`" accept
for module in prefix mphf succinct lpm filter; do
  for profile in "$module" all; do
    schedule_probe "$exotic_target" "$profile" "e0433_${module}_private" E0433 "\`__private\` in \`${module}\`" accept
    schedule_probe "$exotic_target" "$profile" "e0433_${module}_sealed" E0433 "\`sealed\` in \`${module}\`" accept
  done
done
for profile in mphf all; do
  schedule_probe "$exotic_target" "$profile" e0432_mphf_plan E0432 "frost::mphf::MphfPlan" accept
  schedule_probe "$exotic_target" "$profile" e0433_mphf_crate_unlinked E0433 "crate \`frost_mphf\`" accept
done
for profile in prefix all; do
  schedule_probe "$exotic_target" "$profile" e0433_trie_crate_unlinked E0433 "crate \`frost_trie\`" accept
done

# E6: exercise each type/capability pair independently in its isolated feature
# and again with all features enabled.
for profile in filter all; do
  for filter in blocked_bloom xor8 xor16 binary_fuse8 binary_fuse16; do
    for capability in set_contains batch_contains set_get value_ref frozen_set_engine frozen_map_engine; do
      case "$capability" in
        set_contains) needle='SetContains<u64>' ;;
        batch_contains) needle='BatchContains<u64>' ;;
        set_get) needle='SetGet<u64>' ;;
        value_ref) needle='ValueRef<u64>' ;;
        frozen_set_engine) needle='FrozenSetEngine' ;;
        frozen_map_engine) needle='FrozenMapEngine' ;;
      esac
      schedule_probe "$exotic_target" "$profile" "e0277_filter_${filter}_${capability}" E0277 "$needle" accept
    done
  done
  schedule_probe "$exotic_target" "$profile" e0433_filter_crate_unlinked E0433 "crate \`frost_filter\`" accept
done
for profile in mphf all; do
  for capability in value_ref lookup_ref set_contains entries frozen_map_engine; do
    case "$capability" in
      value_ref) needle='ValueRef<u64>' ;;
      lookup_ref) needle='LookupRef<u64>' ;;
      set_contains) needle='SetContains<u64>' ;;
      entries) needle='Entries' ;;
      frozen_map_engine) needle='FrozenMapEngine' ;;
    esac
    schedule_probe "$exotic_target" "$profile" "e0277_static_func_${capability}" E0277 "$needle" accept
  done
done
for rejected in mutable_set_parts mutable_map_parts mutable_set_build mutable_map_build shared_set_parts mutable_set_read \
  mutable_map_read shared_set_read snapshot_mutable_inner snapshot_mutable_filter snapshot_shared_inner snapshot_nested_mutable_inner; do
  schedule_probe "$exotic_target" all "e0277_prefiltered_${rejected}" E0277 "cannot be published in \`SnapshotStore\`" accept
done
schedule_probe "$exotic_target" all e0596_prefiltered_inner_mut E0596 "cannot borrow data in a \`&\` reference as mutable" accept
schedule_probe "$exotic_target" all e0277_prefiltered_deref_mut E0277 'DerefMut' accept
schedule_probe "$exotic_target" all e0277_prefiltered_set_insert E0277 'SetInsert' accept
schedule_probe "$exotic_target" all e0277_prefiltered_set_remove E0277 'SetRemove<u64>' accept
schedule_probe "$exotic_target" all e0277_prefiltered_map_insert E0277 'MapInsert' accept
schedule_probe "$exotic_target" all e0277_prefiltered_map_remove E0277 'MapRemove<u64>' accept

# Fail-closed wrong-span decoy: MUST match ACTUAL and MUST be rejected at TARGET.
schedule_probe "$domain_target" no-default decoy_wrong_span_e0277 E0277 "ExtensionalDomain" reject

# 1. Live anti-vacuity self-checks: empty allowlist MUST fail with error-level
#    `unexpected_cfgs` for each downstream crate's exact target name.
verify_unexpected_cfgs_gate "$domain_manifest" "$domain_target" no-default
verify_unexpected_cfgs_gate "$int_manifest" "$int_target" default
verify_unexpected_cfgs_gate "$profile_manifest" "$profile_target" all
verify_unexpected_cfgs_gate "$exotic_manifest" "$exotic_target" all

# 1b. Isolated downstream dependency-graph checks: `int-set`-only and
#     `interval`-only consumers without facade `alloc` MUST omit `frost-stored`
#     and `frost-buf`.
verify_isolated_dep_graph "$profile_manifest" "$profile_target" int-set "frost-integer" "frost-stored frost-buf"
verify_isolated_dep_graph "$profile_manifest" "$profile_target" interval "frost-interval" "frost-stored frost-buf"
#     The integer fixture's default build (`int-set` alone) MUST also omit
#     `frost-adapters` and `frost-concurrent`; its `roaring-0_12` build MUST
#     resolve `frost-adapters`, which owns the public Roaring adapter.
verify_isolated_dep_graph "$int_manifest" "$int_target" default "frost-integer" \
  "frost-adapters frost-stored frost-buf frost-concurrent"
verify_isolated_dep_graph "$int_manifest" "$int_target" roaring-0_12 "frost-adapters" ""
#     Each exotic feature alone MUST resolve its own package and omit the
#     stored, buffer, adapter and concurrent packages and the other three
#     exotic packages.
exotic_common_forbidden="frost-stored frost-buf frost-adapters frost-concurrent"
verify_isolated_dep_graph "$exotic_manifest" "$exotic_target" prefix "frost-trie" \
  "$exotic_common_forbidden frost-mphf frost-integer frost-interval frost-filter"
verify_isolated_dep_graph "$exotic_manifest" "$exotic_target" mphf "frost-mphf" \
  "$exotic_common_forbidden frost-trie frost-integer frost-interval frost-filter"
verify_isolated_dep_graph "$exotic_manifest" "$exotic_target" succinct "frost-integer" \
  "$exotic_common_forbidden frost-trie frost-mphf frost-interval frost-filter"
verify_isolated_dep_graph "$exotic_manifest" "$exotic_target" lpm "frost-interval" \
  "$exotic_common_forbidden frost-trie frost-mphf frost-integer frost-filter"
verify_isolated_dep_graph "$exotic_manifest" "$exotic_target" filter "frost-filter" \
  "$exotic_common_forbidden frost-trie frost-mphf frost-integer frost-interval"

# 2. Emit fresh compiler `dep-info` files across scheduled feature profiles
#    (lib + test) and verify every `*.rs` file under each downstream `src/` is
#    linked and compiled (preventing orphan `src/*.rs` files from bypassing
#    `rustc --check-cfg`).
domain_dep_nodef_lib="$temporary/domain_nodef_lib.d"
domain_dep_nodef_test="$temporary/domain_nodef_test.d"
domain_dep_all_lib="$temporary/domain_all_lib.d"
domain_dep_all_test="$temporary/domain_all_test.d"
int_dep_def_lib="$temporary/int_def_lib.d"
int_dep_def_test="$temporary/int_def_test.d"
profile_dep_alloc_lib="$temporary/profile_alloc_lib.d"
profile_dep_alloc_test="$temporary/profile_alloc_test.d"
profile_dep_int_lib="$temporary/profile_int_lib.d"
profile_dep_int_test="$temporary/profile_int_test.d"
profile_dep_interval_lib="$temporary/profile_interval_lib.d"
profile_dep_interval_test="$temporary/profile_interval_test.d"
profile_dep_all_lib="$temporary/profile_all_lib.d"
profile_dep_all_test="$temporary/profile_all_test.d"

emit_profile_dep_info "$domain_manifest" "$domain_target" no-default lib "$domain_expected_probes" "$domain_dep_nodef_lib"
emit_profile_dep_info "$domain_manifest" "$domain_target" no-default test "$domain_expected_probes" "$domain_dep_nodef_test"
emit_profile_dep_info "$domain_manifest" "$domain_target" all lib "$domain_expected_probes" "$domain_dep_all_lib"
emit_profile_dep_info "$domain_manifest" "$domain_target" all test "$domain_expected_probes" "$domain_dep_all_test"
check_source_inventory "$domain_src_dir" \
  "$domain_dep_nodef_lib" "$domain_dep_nodef_test" "$domain_dep_all_lib" "$domain_dep_all_test"
source_inventory_checks=$((source_inventory_checks + 1))

emit_profile_dep_info "$int_manifest" "$int_target" default lib "$int_expected_probes" "$int_dep_def_lib"
emit_profile_dep_info "$int_manifest" "$int_target" default test "$int_expected_probes" "$int_dep_def_test"
check_source_inventory "$int_src_dir" "$int_dep_def_lib" "$int_dep_def_test"
source_inventory_checks=$((source_inventory_checks + 1))

emit_profile_dep_info "$profile_manifest" "$profile_target" alloc lib "$profile_expected_probes" "$profile_dep_alloc_lib"
emit_profile_dep_info "$profile_manifest" "$profile_target" alloc test "$profile_expected_probes" "$profile_dep_alloc_test"
emit_profile_dep_info "$profile_manifest" "$profile_target" int-set lib "$profile_expected_probes" "$profile_dep_int_lib"
emit_profile_dep_info "$profile_manifest" "$profile_target" int-set test "$profile_expected_probes" "$profile_dep_int_test"
emit_profile_dep_info "$profile_manifest" "$profile_target" interval lib "$profile_expected_probes" "$profile_dep_interval_lib"
emit_profile_dep_info "$profile_manifest" "$profile_target" interval test "$profile_expected_probes" "$profile_dep_interval_test"
emit_profile_dep_info "$profile_manifest" "$profile_target" all lib "$profile_expected_probes" "$profile_dep_all_lib"
emit_profile_dep_info "$profile_manifest" "$profile_target" all test "$profile_expected_probes" "$profile_dep_all_test"
check_source_inventory "$profile_src_dir" \
  "$profile_dep_alloc_lib" "$profile_dep_alloc_test" \
  "$profile_dep_int_lib" "$profile_dep_int_test" \
  "$profile_dep_interval_lib" "$profile_dep_interval_test" \
  "$profile_dep_all_lib" "$profile_dep_all_test"
source_inventory_checks=$((source_inventory_checks + 1))

exotic_dep_files=()
for profile in prefix mphf succinct lpm filter all; do
  for cargo_profile in lib test; do
    dep_file="$temporary/exotic_${profile}_${cargo_profile}.d"
    emit_profile_dep_info "$exotic_manifest" "$exotic_target" "$profile" "$cargo_profile" \
      "$exotic_expected_probes" "$dep_file"
    exotic_dep_files+=("$dep_file")
  done
done
check_source_inventory "$exotic_src_dir" "${exotic_dep_files[@]}"
source_inventory_checks=$((source_inventory_checks + 1))

# 3. Execute positive sibling unit test suites under exact per-target allowlists
#    so `rustc` enforces `forbid(unexpected_cfgs)` across all `cfg`-active code
#    (including `#[path]`, `include!`, macro expansions, and test-mode items)
#    under the scheduled feature profiles. Dead `#[cfg(any())]` blocks and
#    uninvoked `macro_rules!` bodies are outside `rustc` compilation.
run_positive_sibling "$domain_manifest" "$domain_target" no-default "$domain_expected_probes"
run_positive_sibling "$domain_manifest" "$domain_target" all "$domain_expected_probes"
run_positive_sibling "$int_manifest" "$int_target" default "$int_expected_probes"
run_positive_sibling "$int_manifest" "$int_target" roaring-0_12 "$int_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" std "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc,jiff-0_2 "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc,time-0_3 "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc,serde-1 "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc,int-set "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" alloc,interval "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" int-set "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" interval "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" arc-swap-1 "$profile_expected_probes"
run_positive_sibling "$profile_manifest" "$profile_target" all "$profile_expected_probes"
for profile in default prefix mphf succinct lpm filter all; do
  run_positive_sibling "$exotic_manifest" "$exotic_target" "$profile" "$exotic_expected_probes"
done

# 4. Execute all scheduled negative compile-fail probes and wrong-span decoys
#    under the exact per-target allowlist, unconditional `unexpected_cfgs` veto,
#    and test-profile metadata check for `#[cfg(all(test, frost_compile_fail_probe = ...))]`.
checked=0
for ((idx = 0; idx < ${#sched_probe[@]}; idx++)); do
  case "${sched_target[idx]}" in
    "$domain_target")
      run_manifest=$domain_manifest
      run_source=$domain_source
      run_expected=$domain_expected_probes
      ;;
    "$int_target")
      run_manifest=$int_manifest
      run_source=$int_source
      run_expected=$int_expected_probes
      ;;
    "$profile_target")
      run_manifest=$profile_manifest
      run_source=$profile_source
      run_expected=$profile_expected_probes
      ;;
    "$exotic_target")
      run_manifest=$exotic_manifest
      run_source=$exotic_source
      run_expected=$exotic_expected_probes
      ;;
    *)
      printf 'error: unknown scheduled target %s\n' "${sched_target[idx]}" >&2
      exit 2
      ;;
  esac
  run_negative_probe \
    "$run_manifest" "$run_source" "${sched_target[idx]}" "src/lib.rs" \
    "${sched_profile[idx]}" "${sched_probe[idx]}" "${sched_code[idx]}" \
    "${sched_needle[idx]}" "${sched_mode[idx]}" "${sched_forbid[idx]}" \
    "$run_expected"
  if [[ ${sched_mode[idx]} == accept ]]; then
    checked=$((checked + 1))
  fi
done

printf 'Verified %s structured compile-fail probe runs across %s probes (%s positive sibling test runs + %s fail-closed wrong-span decoy rejected + %s unexpected_cfgs anti-vacuity gates + %s dep-info source-inventory checks + %s isolated dep-graph checks).\n' \
  "$checked" "$unique_probes" "$positive_runs" "$unique_decoys" "$unexpected_cfgs_gates" "$source_inventory_checks" "$dep_graph_checks"
