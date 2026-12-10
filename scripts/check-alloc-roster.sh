#!/usr/bin/env bash
# Verify allocation-accounting harness completeness, configured ceilings, and
# strict CLI selector behavior against the checked-in expected roster.
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage:
  scripts/check-alloc-roster.sh [--roster <path>] [--check-cli] [--target-name <name>] \
    <suite> --binary <executable>
  scripts/check-alloc-roster.sh [--roster <path>] [--check-cli] [--target-name <name>] \
    <suite> --cargo-build -- <cargo-test-command...>
  scripts/check-alloc-roster.sh [--roster <path>] [--repo-root <dir>] --verify-archive <json>
EOF
  exit 2
}

roster_path="crates/frost-collections/verification/metadata/allocation-rosters.json"
repo_root="."
archive_path=""
check_cli=0
target_name=""
suite=""
mode=""
binary_path=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --roster)
      [ "$#" -ge 2 ] || usage
      roster_path="$2"
      shift 2
      ;;
    --repo-root)
      [ "$#" -ge 2 ] || usage
      repo_root="$2"
      shift 2
      ;;
    --verify-archive)
      [ "$#" -ge 2 ] || usage
      mode="archive"
      archive_path="$2"
      shift 2
      ;;
    --check-cli)
      check_cli=1
      shift
      ;;
    --target-name)
      [ "$#" -ge 2 ] || usage
      target_name="$2"
      shift 2
      ;;
    --binary)
      [ "$#" -ge 2 ] || usage
      mode="binary"
      binary_path="$2"
      shift 2
      break
      ;;
    --cargo-build)
      mode="cargo"
      shift
      [ "${1:-}" = "--" ] || usage
      shift
      break
      ;;
    -*)
      usage
      ;;
    *)
      if [ -z "$suite" ]; then
        suite="$1"
        shift
      else
        usage
      fi
      ;;
  esac
done

if [ "$mode" != "archive" ]; then
  [ -n "$suite" ] || usage
fi
[ -n "$mode" ] || usage
if [ "$mode" = "binary" ] && [ "$#" -ne 0 ]; then
  usage
fi
if [ "$mode" = "cargo" ] && [ "$#" -eq 0 ]; then
  usage
fi
if [ "$mode" = "archive" ] && [ "$#" -ne 0 ]; then
  usage
fi
if [ -z "$target_name" ]; then
  target_name="$suite"
fi
if [ "$mode" != "archive" ] && [ ! -f "$roster_path" ]; then
  echo "error: allocation roster not found: $roster_path" >&2
  exit 1
fi
if [ "$mode" = "archive" ] && [ ! -f "$archive_path" ]; then
  echo "error: allocation archive not found: $archive_path" >&2
  exit 1
fi

jq_bin="${JQ:-jq}"
if ! command -v "$jq_bin" >/dev/null 2>&1; then
  echo "error: jq is required to verify allocation rosters" >&2
  exit 1
fi

tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/frost-alloc-roster.XXXXXX")
cleanup() {
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

if [ "$mode" = "archive" ]; then
  git_bin="${GIT:-git}"
  # shellcheck disable=SC2016
  archive_meta=$("$jq_bin" -sr '
    if length != 1 or (.[0] | type) != "object" then
      error("allocation archive must contain a single JSON object")
    else
      .[0] |
      if .schema != "frost-alloc-accounting/v1" then
        error("unexpected archive schema: " + (.schema | tostring))
      elif (.suite | type) != "string" or (.suite | length) == 0 then
        error("archive missing suite name")
      elif (.source_revision | type) != "string" or (.source_revision | test("^[0-9a-f]{40}$") | not) then
        error("archive missing 40-hex source_revision")
      elif (.source_dirty | type) != "boolean" then
        error("archive missing boolean source_dirty")
      else
        "\(.suite)\t\(.source_revision)\t\(.source_dirty)"
      end
    end
  ' "$archive_path")
  archive_suite=${archive_meta%%$'\t'*}
  rest_meta=${archive_meta#*$'\t'}
  archive_rev=${rest_meta%%$'\t'*}
  archive_dirty=${rest_meta#*$'\t'}
  if [ -n "$suite" ] && [ "$suite" != "$archive_suite" ]; then
    echo "error: archive suite mismatch: expected $suite, got $archive_suite" >&2
    exit 1
  fi
  suite="$archive_suite"
  if [ "$archive_dirty" != "false" ]; then
    echo "error: archived allocation receipt $archive_path must have source_dirty=false (got $archive_dirty)" >&2
    exit 1
  fi
  rev_roster="$tmp_dir/rev-roster.json"
  if ! "$git_bin" -C "$repo_root" show "${archive_rev}:${roster_path}" >"$rev_roster" 2>/dev/null; then
    echo "error: cannot read ${roster_path} at recorded source_revision ${archive_rev} in ${repo_root}" >&2
    exit 1
  fi
  archive_list_json="$tmp_dir/archive-list.json"
  "$jq_bin" -c '[.cases[] | .case]' "$archive_path" >"$archive_list_json"
  # Validate archived cases and ceilings strictly against the roster at source_revision.
  # shellcheck disable=SC2016
  "$jq_bin" -rn \
    --arg suite "$suite" \
    --arg rev "$archive_rev" \
    --slurpfile roster "$rev_roster" \
    --slurpfile actual "$archive_path" '
    def duplicates:
      group_by(.) | map(select(length > 1) | .[0]);
    ($roster[0]) as $r
    | ($actual[0]) as $a
    | (if $r.schema != "frost-alloc-rosters/v1" then
         ["unexpected roster schema at " + $rev + ": " + ($r.schema | tostring)]
       else [] end)
    + (if ($r.suites[$suite] | type) != "array" or ($r.suites[$suite] | length) == 0 then
         ["missing or empty suite " + $suite + " in roster at " + $rev]
       else [] end)
    + (if ($a.cases | type) != "array" then
         ["archive cases must be an array"]
       else [] end)
    | . as $hdr_errs
    | if ($hdr_errs | length) > 0 then
        $hdr_errs
      else
        ($r.suites[$suite]) as $exp_rows
        | ($exp_rows | map(.case)) as $exp_names
        | ($a.cases | map(.case)) as $got_names
        | ($exp_names | unique) as $exp_set
        | ($got_names | unique) as $got_set
        | ([$exp_names | duplicates[] | "duplicate case in roster at " + $rev + ": " + .])
        + ([$got_names | duplicates[] | "duplicate case in archive: " + .])
        + ([($exp_set - $got_set)[] | "missing case in archive vs roster at " + $rev + ": " + .])
        + ([($got_set - $exp_set)[] | "extra case in archive vs roster at " + $rev + ": " + .])
        + (
            ($exp_rows | map({key: .case, value: .}) | from_entries) as $exp_map
            | [
                $a.cases[]
                | select($exp_map[.case] != null)
                | . as $got
                | $exp_map[.case] as $want
                | (if ($got.max_allocs != $want.max_allocs)
                      or ($got.max_reallocs != $want.max_reallocs)
                      or ($got.max_bytes != $want.max_bytes) then
                     "ceiling mismatch at " + $rev + " for " + $got.case
                   else empty end),
                  (if ($got.allocs | type) != "number"
                      or ($got.reallocs | type) != "number"
                      or ($got.bytes | type) != "number"
                      or $got.allocs < 0 or $got.reallocs < 0 or $got.bytes < 0
                      or $got.allocs > $got.max_allocs
                      or $got.reallocs > $got.max_reallocs
                      or $got.bytes > $got.max_bytes then
                     "invalid or over-budget measurement for " + $got.case
                   else empty end)
              ]
          )
      end
    | if length > 0 then
        (map("error: " + .) | join("\n")) | halt_error(1)
      else
        "alloc-archive: " + $suite + " verified against roster at " + ($rev[0:8]) + " (" + (($actual[0].cases | length) | tostring) + " cases)"
      end
  '
  exit 0
fi

if [ "$mode" = "cargo" ]; then
  build_json="$tmp_dir/cargo-build.jsonl"
  "$@" --no-run --message-format=json >"$build_json"
  # shellcheck disable=SC2016
  binary_path=$(
    "$jq_bin" -r --arg name "$target_name" '
      select(.reason == "compiler-artifact" and .target.name == $name and .executable != null)
      | .executable
    ' "$build_json" | tail -n 1
  )
  if [ -z "$binary_path" ]; then
    echo "error: failed to resolve compiled test executable for target $target_name" >&2
    exit 1
  fi
fi

if [ ! -x "$binary_path" ]; then
  echo "error: allocation test binary is not executable: $binary_path" >&2
  exit 1
fi

list_out="$tmp_dir/list.txt"
list_err="$tmp_dir/list.err"
json_out="$tmp_dir/run.json"
json_err="$tmp_dir/run.err"

if ! "$binary_path" --list >"$list_out" 2>"$list_err"; then
  cat "$list_err" >&2
  echo "error: $suite --list failed" >&2
  exit 1
fi

if ! "$binary_path" --json >"$json_out" 2>"$json_err"; then
  cat "$json_err" >&2
  echo "error: $suite --json failed" >&2
  exit 1
fi

list_json="$tmp_dir/list.json"
"$jq_bin" -Rn '
  [inputs | select(length > 0)]
  | map(
      if endswith(": test") then
        sub(": test$"; "")
      else
        error("malformed --list line: " + .)
      end
    )
' <"$list_out" >"$list_json"

validate_roster_pair() {
  local v_roster="$1"
  local v_listed="$2"
  local v_actual="$3"
  # shellcheck disable=SC2016
  "$jq_bin" -rn \
    --arg suite "$suite" \
    --slurpfile roster "$v_roster" \
    --slurpfile listed "$v_listed" \
    --slurpfile actual "$v_actual" '
  def duplicates:
    group_by(.) | map(select(length > 1) | .[0]);

  ($roster[0]) as $r
  | ($listed[0]) as $l
  | ($actual[0]) as $a
  | (if $r.schema != "frost-alloc-rosters/v1" then
       ["unexpected roster schema: " + ($r.schema | tostring)]
     else [] end)
  + (if ($r.suites[$suite] | type) != "array" or ($r.suites[$suite] | length) == 0 then
       ["missing or empty suite in roster: " + $suite]
     else [] end)
  + (if $a.schema != "frost-alloc-accounting/v1" then
       ["unexpected json output schema: " + ($a.schema | tostring)]
     else [] end)
  + (if $a.suite != $suite then
       ["json output suite mismatch: expected " + $suite + ", got " + ($a.suite | tostring)]
     else [] end)
  + (if ($a.cases | type) != "array" then
       ["json output cases must be an array"]
     else [] end)
  | . as $header_errs
  | if ($header_errs | length) > 0 then
      $header_errs
    else
      ($r.suites[$suite]) as $exp_rows
      | ($exp_rows | map(.case)) as $exp_names
      | ($a.cases | map(.case)) as $json_names
      | ($exp_names | unique) as $exp_set
      | ($l | unique) as $list_set
      | ($json_names | unique) as $json_set
      | ([$exp_names | duplicates[] | "duplicate case in roster: " + .])
      + ([$l | duplicates[] | "duplicate case in --list: " + .])
      + ([$json_names | duplicates[] | "duplicate case in --json: " + .])
      + ([($exp_set - $list_set)[] | "missing case in --list: " + .])
      + ([($list_set - $exp_set)[] | "extra case in --list: " + .])
      + ([($exp_set - $json_set)[] | "missing case in --json: " + .])
      + ([($json_set - $exp_set)[] | "extra case in --json: " + .])
      + (
          ($exp_rows | map({key: .case, value: .}) | from_entries) as $exp_map
          | [
              $a.cases[]
              | select($exp_map[.case] != null)
              | . as $got
              | $exp_map[.case] as $want
              | (if ($got.max_allocs != $want.max_allocs)
                    or ($got.max_reallocs != $want.max_reallocs)
                    or ($got.max_bytes != $want.max_bytes) then
                   "ceiling mismatch for " + $got.case
                   + ": expected ("
                   + ($want.max_allocs | tostring) + ","
                   + ($want.max_reallocs | tostring) + ","
                   + ($want.max_bytes | tostring)
                   + "), got ("
                   + ($got.max_allocs | tostring) + ","
                   + ($got.max_reallocs | tostring) + ","
                   + ($got.max_bytes | tostring) + ")"
                 else empty end),
                (if ($got.allocs | type) != "number"
                    or ($got.reallocs | type) != "number"
                    or ($got.bytes | type) != "number"
                    or $got.allocs < 0 or $got.reallocs < 0 or $got.bytes < 0
                    or $got.allocs > $got.max_allocs
                    or $got.reallocs > $got.max_reallocs
                    or $got.bytes > $got.max_bytes then
                   "invalid or over-budget measurement for " + $got.case
                 else empty end)
            ]
        )
    end
  | if length > 0 then
      (map("error: " + .) | join("\n")) | halt_error(1)
    else
      "alloc-roster: " + $suite + " verified (" + (($actual[0].cases | length) | tostring) + " cases, exact ceilings match)"
    end
'
}

validate_roster_pair "$roster_path" "$list_json" "$json_out"

expect_exit_2() {
  local label="$1"
  local expect_stderr_substr="$2"
  shift 2
  local out_file="$tmp_dir/cli.out"
  local err_file="$tmp_dir/cli.err"
  local rc=0
  "$binary_path" "$@" >"$out_file" 2>"$err_file" || rc=$?
  if [ "$rc" -ne 2 ]; then
    echo "error: CLI check '$label' expected exit 2, got $rc (stdout: $(cat "$out_file"), stderr: $(cat "$err_file"))" >&2
    exit 1
  fi
  if [ -s "$out_file" ]; then
    echo "error: CLI check '$label' exited 2 with unexpected stdout: $(cat "$out_file")" >&2
    exit 1
  fi
  if [ ! -s "$err_file" ]; then
    echo "error: CLI check '$label' exited 2 without stderr diagnostic" >&2
    exit 1
  fi
  if [ -n "$expect_stderr_substr" ]; then
    case "$(cat "$err_file")" in
      *"$expect_stderr_substr"*) ;;
      *)
        echo "error: CLI check '$label' stderr missing '$expect_stderr_substr': $(cat "$err_file")" >&2
        exit 1
        ;;
    esac
  fi
}

if [ "$check_cli" -eq 1 ]; then
  # shellcheck disable=SC2016
  first_case=$("$jq_bin" -r --arg suite "$suite" '.suites[$suite][0].case' "$roster_path")

  expect_exit_2 "mixed valid+invalid --case" "__frost_missing_case__" \
    --case "$first_case" --case "__frost_missing_case__"
  expect_exit_2 "plain unmatched filter" "no cases matched" \
    "__frost_missing_filter__"
  expect_exit_2 "empty --case=" "--case=" \
    "--case="
  expect_exit_2 "trailing --case" "--case" \
    --case
  expect_exit_2 "unknown option" "--frost-unknown-switch" \
    --frost-unknown-switch
  expect_exit_2 "filtered empty --list" "no cases matched" \
    --list "__frost_missing_filter__"
  expect_exit_2 "skip-only empty --list" "no cases matched" \
    --list --skip "$suite"

  # Built-in deletion negative control: dropping the first registered case from
  # both --list and --json MUST be rejected by validate_roster_pair.
  deleted_list_json="$tmp_dir/deleted-list.json"
  deleted_actual_json="$tmp_dir/deleted-actual.json"
  deleted_err="$tmp_dir/deleted.err"
  # shellcheck disable=SC2016
  "$jq_bin" --arg drop "$first_case" 'map(select(. != $drop))' "$list_json" >"$deleted_list_json"
  # shellcheck disable=SC2016
  "$jq_bin" --arg drop "$first_case" '.cases |= map(select(.case != $drop))' "$json_out" >"$deleted_actual_json"
  del_rc=0
  validate_roster_pair "$roster_path" "$deleted_list_json" "$deleted_actual_json" >/dev/null 2>"$deleted_err" || del_rc=$?
  if [ "$del_rc" -eq 0 ]; then
    echo "error: deletion negative control unexpectedly passed for $suite" >&2
    exit 1
  fi
  case "$(cat "$deleted_err")" in
    *"missing case in --list: $first_case"*"missing case in --json: $first_case"*) ;;
    *)
      echo "error: deletion negative control lacked expected missing-case diagnostics: $(cat "$deleted_err")" >&2
      exit 1
      ;;
  esac

  ignored_out="$tmp_dir/ignored.out"
  ignored_err="$tmp_dir/ignored.err"
  if ! "$binary_path" --list --ignored >"$ignored_out" 2>"$ignored_err"; then
    cat "$ignored_err" >&2
    echo "error: CLI check '--list --ignored' failed" >&2
    exit 1
  fi
  if [ -s "$ignored_out" ]; then
    echo "error: CLI check '--list --ignored' expected empty stdout, got: $(cat "$ignored_out")" >&2
    exit 1
  fi

  exact_list_out="$tmp_dir/exact-list.out"
  exact_list_err="$tmp_dir/exact-list.err"
  if ! "$binary_path" --list --case "$first_case" >"$exact_list_out" 2>"$exact_list_err"; then
    cat "$exact_list_err" >&2
    echo "error: CLI check '--list --case $first_case' failed" >&2
    exit 1
  fi
  if [ "$(cat "$exact_list_out")" != "$first_case: test" ]; then
    echo "error: CLI check '--list --case $first_case' stdout mismatch: $(cat "$exact_list_out")" >&2
    exit 1
  fi

  exact_json_out="$tmp_dir/exact-run.json"
  exact_json_err="$tmp_dir/exact-run.err"
  if ! "$binary_path" --case "$first_case" --json >"$exact_json_out" 2>"$exact_json_err"; then
    cat "$exact_json_err" >&2
    echo "error: CLI check '--case $first_case --json' failed" >&2
    exit 1
  fi
  if [ -s "$exact_json_err" ]; then
    echo "error: CLI check '--case $first_case --json' wrote unexpected stderr: $(cat "$exact_json_err")" >&2
    exit 1
  fi
  # shellcheck disable=SC2016
  "$jq_bin" -e --arg want "$first_case" '
    (.cases | length) == 1 and .cases[0].case == $want
  ' "$exact_json_out" >/dev/null

  echo "alloc-roster: $suite CLI checks passed (exit-2 negatives, --ignored, exact --case)"
fi
