#!/usr/bin/env bash
# Normalized branch and 10-profile isolated facade coverage observation driver
# for frost-wou.7. Targets Bash 3.2+ and requires jq (zero Python).
set -euo pipefail
export LC_ALL=C

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
policy_file=${FROST_COVERAGE_POLICY:-"$root/verification/coverage/coverage-policy.json"}
cargo_bin=${CARGO:-cargo}
rustc_bin=${RUSTC:-rustc}
jq_bin=${JQ:-jq}
git_bin=${GIT:-git}
ignore_regex=${COVERAGE_IGNORE_REGEX:-'(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/'}
nightly_toolchain=${MIRI_TOOLCHAIN:-nightly-2026-11-08}

usage() {
  cat >&2 <<'EOF'
Usage:
  scripts/coverage-observe.sh list-profiles
  scripts/coverage-observe.sh check-ratchet --baseline <path> --raw <path> [--policy <path>] [--root <dir>]
  scripts/coverage-observe.sh validate-workspace --raw <path> --output <path> [options]
  scripts/coverage-observe.sh validate-branch --raw <path> --output <path> [options]
  scripts/coverage-observe.sh branch [--output-dir <dir>] [--target-dir <dir>]
  scripts/coverage-observe.sh profile <name> [--output-dir <dir>] [--target-dir <dir>]
  scripts/coverage-observe.sh profiles [--output-dir <dir>] [--target-dir <dir>]
  scripts/coverage-observe.sh compare [--allow-denominator-delta] [--policy <path>] <baseline.json> <candidate.json>
EOF
}

require_tool() {
  local tool=$1
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'error: required tool not found: %s\n' "$tool" >&2
    exit 2
  fi
}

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

sha256_stdin() {
  local out=""
  if command -v sha256sum >/dev/null 2>&1; then
    out=$(sha256sum)
    printf '%s\n' "${out%% *}"
  elif command -v shasum >/dev/null 2>&1; then
    out=$(shasum -a 256)
    printf '%s\n' "${out%% *}"
  else
    printf 'error: neither sha256sum nor shasum is available\n' >&2
    exit 2
  fi
}

validate_llvm_pair() {
  local cov_set=0 prof_set=0
  if [[ -n ${LLVM_COV:-} ]]; then cov_set=1; fi
  if [[ -n ${LLVM_PROFDATA:-} ]]; then prof_set=1; fi
  if ((cov_set != prof_set)); then
    printf 'error: LLVM_COV and LLVM_PROFDATA must both be set when overriding LLVM tools\n' >&2
    exit 2
  fi
  if ((cov_set == 1)); then
    if [[ ! -x $LLVM_COV ]]; then
      printf 'error: LLVM_COV is not executable: %s\n' "$LLVM_COV" >&2
      exit 2
    fi
    if [[ ! -x $LLVM_PROFDATA ]]; then
      printf 'error: LLVM_PROFDATA is not executable: %s\n' "$LLVM_PROFDATA" >&2
      exit 2
    fi
    llvm_pair_scope="external_llvm_pair"
    llvm_cov_version=$("$LLVM_COV" --version 2>&1 | sed -n '1p' || printf 'unknown')
    llvm_profdata_version=$("$LLVM_PROFDATA" --version 2>&1 | sed -n '1p' || printf 'unknown')
  else
    llvm_pair_scope="bundled_llvm_tools"
    llvm_cov_version="bundled"
    llvm_profdata_version="bundled"
  fi
}

collect_env_metadata() {
  local toolchain_arg=${1:-}
  observed_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  if "$git_bin" -C "$root" rev-parse HEAD >/dev/null 2>&1; then
    source_revision=$("$git_bin" -C "$root" rev-parse HEAD)
    if [[ -n $("$git_bin" -C "$root" status --porcelain 2>/dev/null) ]]; then
      source_dirty=true
    else
      source_dirty=false
    fi
  else
    source_revision="unknown"
    source_dirty=true
  fi

  if [[ -n $toolchain_arg && -z ${RUSTC:-} ]]; then
    if rustc_verbose=$("$rustc_bin" "+$toolchain_arg" -vV 2>/dev/null); then
      :
    else
      rustc_verbose=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\nrelease: unknown\ncommit-hash: unknown\n')
    fi
  else
    rustc_verbose=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\nrelease: unknown\ncommit-hash: unknown\n')
  fi

  host_triple=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p')
  [[ -n $host_triple ]] || host_triple="unknown"
  rustc_release=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("release: ")) | sub("^release: "; "")' | sed -n '1p')
  [[ -n $rustc_release ]] || rustc_release="unknown"
  rustc_commit=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("commit-hash: ")) | sub("^commit-hash: "; "")' | sed -n '1p')
  [[ -n $rustc_commit ]] || rustc_commit="unknown"
  effective_target=${CARGO_BUILD_TARGET:-$host_triple}

  cargo_version=$("$cargo_bin" --version 2>/dev/null | sed -n '1p' || printf 'cargo unknown')
  cargo_llvm_cov_version=$("$cargo_bin" llvm-cov --version 2>/dev/null | sed -n '1p' || printf 'cargo-llvm-cov unknown')
}

json_array_from_args() {
  if (($# == 0)); then
    printf '[]\n'
  else
    printf '%s\n' "$@" | "$jq_bin" -R . | "$jq_bin" -s .
  fi
}

compute_denominator_fingerprint() {
  local files_json=$1
  local canonical=""
  canonical=$(printf '%s\n' "$files_json" | "$jq_bin" -c '
    sort_by(.path) | map({
      path: .path,
      lines: .summary.lines.count,
      regions: .summary.regions.count,
      functions: .summary.functions.count,
      branches: .summary.branches.count
    })
  ')
  printf '%s' "$canonical" | sha256_stdin
}

normalize_raw_summary() {
  local raw_path=$1
  local root_prefix=$2
  # jq variables use $ inside single-quoted expressions.
  # shellcheck disable=SC2016
  "$jq_bin" -e --arg root_prefix "$root_prefix" '
    def check_metric($m; $name):
      if ($m | type) != "object" then
        error("missing or malformed metric object: " + $name)
      elif (($m.count | type) != "number") or (($m.covered | type) != "number") then
        error("non-numeric count or covered in metric: " + $name)
      elif (($m.count | floor) != $m.count) or (($m.covered | floor) != $m.covered) then
        error("non-integer count or covered in metric: " + $name)
      elif ($m.count < 0) or ($m.covered < 0) or ($m.covered > $m.count) then
        error("invalid metric bounds in " + $name)
      else
        {
          covered: $m.covered,
          count: $m.count,
          percent: (if $m.count > 0 then ($m.covered * 100 / $m.count) else null end),
          status: (if $m.count > 0 then "measured" else "unmeasured" end)
        }
      end;
    def norm_path($p):
      ($p | gsub("\\\\"; "/")) as $s |
      if ($root_prefix != "" and ($s | startswith($root_prefix + "/"))) then
        $s | ltrimstr($root_prefix + "/")
      elif ($s | test("(^|/)crates/[^/]+/src/")) then
        $s | sub("^.*?/(crates/[^/]+/src/)"; "crates/" + (capture("crates/(?<pkg>[^/]+)/src/").pkg) + "/src/")
      else
        $s
      end;
    if ((.data | type) != "array") or ((.data | length) != 1) then
      error("expected single LLVM coverage export in .data[0]")
    else
      .data[0] as $d |
      if ($d.totals | type) != "object" then
        error("missing .data[0].totals")
      elif ($d.files | type) != "array" then
        error("missing .data[0].files array")
      else
        {
          totals: {
            lines: check_metric($d.totals.lines; "lines"),
            functions: check_metric($d.totals.functions; "functions"),
            regions: check_metric($d.totals.regions; "regions"),
            branches: check_metric($d.totals.branches; "branches"),
            instantiations: (
              if ($d.totals.instantiations | type) == "object" then
                check_metric($d.totals.instantiations; "instantiations")
              else
                {covered: 0, count: 0, percent: null, status: "unmeasured"}
              end
            )
          },
          files: (
            ($d.files // []) | map({
              path: norm_path(.filename // .path // ""),
              summary: {
                lines: check_metric(.summary.lines; "file.lines"),
                functions: check_metric(.summary.functions; "file.functions"),
                regions: check_metric(.summary.regions; "file.regions"),
                branches: (
                  if (.summary.branches | type) == "object" then
                    check_metric(.summary.branches; "file.branches")
                  else
                    {covered: 0, count: 0, percent: null, status: "unmeasured"}
                  end
                )
              }
            }) | sort_by(.path)
          )
        }
      end
    end
  ' "$raw_path"
}

parse_cargo_tree_graph() {
  local label=$1
  local tree_output=$2

  # shellcheck disable=SC2016
  printf '%s\n' "$tree_output" | "$jq_bin" -Rs \
    --arg label "$label" '
    def trim: sub("^\\s+"; "") | sub("\\s+$"; "");
    (split("\n") | map(gsub("\r$"; "") | trim) | map(select(length > 0))) as $lines |
    if ($lines | length) == 0 then
      error("cargo tree returned empty feature graph for " + $label)
    else
      ([ $lines[]
         | sub(" \\(\\*\\)$"; "")
         | . as $line
         | if test("^(?<pkg>[A-Za-z0-9_-]+) (?<ver>v?[0-9][^ ]*)(?: \\([^()]+\\))* \\[(?<feats>[^\\]]*)\\]$") then
             capture("^(?<pkg>[A-Za-z0-9_-]+) (?<ver>v?[0-9][^ ]*)(?: \\([^()]+\\))* \\[(?<feats>[^\\]]*)\\]$")
             | {
                 pkg: .pkg,
                 version: .ver,
                 features: (.feats | split(",") | map(trim) | map(select(length > 0)) | unique | sort)
               }
           else
             error("malformed cargo tree line for " + $label + ": " + $line)
           end
      ]) as $nodes |
      if ($nodes | length) != ($lines | length) then
        error("parsed node count mismatch for " + $label)
      else
        $nodes | unique | sort_by(.pkg, .version, (.features | join(",")))
      end
    end
  '
}

cmd_list_profiles() {
  require_tool "$jq_bin"
  if [[ ! -f $policy_file ]]; then
    printf 'error: coverage policy not found: %s\n' "$policy_file" >&2
    return 2
  fi
  local out=""
  # shellcheck disable=SC2016
  if ! out=$("$jq_bin" -er '
    def canonical_roster:
      ["alloc", "concurrent", "core-only", "filter", "int-set", "interval", "lpm", "mphf", "prefix", "succinct"];
    if (.isolated_profiles | type) != "object" or (.isolated_profiles.profiles | type) != "array" then
      error("coverage policy missing .isolated_profiles.profiles array")
    else
      (.isolated_profiles.profiles | map(.name)) as $names |
      if any($names[]; (type != "string") or (length == 0)) then
        error("coverage policy contains empty or non-string profile name")
      elif ($names | length) != ($names | unique | length) then
        error("coverage policy contains duplicate profile names")
      elif ($names | sort) != canonical_roster then
        error("coverage policy profile roster does not match canonical 10-profile set")
      else
        $names[]
      end
    end
  ' "$policy_file"); then
    printf 'error: invalid coverage policy: %s\n' "$policy_file" >&2
    return 2
  fi
  printf '%s\n' "$out"
}

cmd_check_ratchet() {
  require_tool "$jq_bin"
  local base_path="" raw_path="" pol_path="$policy_file" check_root="$root"
  while (($# > 0)); do
    case $1 in
      --baseline)
        (($# >= 2)) || {
          printf 'error: --baseline requires a value\n' >&2
          exit 2
        }
        base_path=$2
        shift 2
        ;;
      --raw)
        (($# >= 2)) || {
          printf 'error: --raw requires a value\n' >&2
          exit 2
        }
        raw_path=$2
        shift 2
        ;;
      --policy)
        (($# >= 2)) || {
          printf 'error: --policy requires a value\n' >&2
          exit 2
        }
        pol_path=$2
        shift 2
        ;;
      --root)
        (($# >= 2)) || {
          printf 'error: --root requires a value\n' >&2
          exit 2
        }
        check_root=$2
        shift 2
        ;;
      *)
        printf 'error: unknown check-ratchet option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ -z $base_path || -z $raw_path ]]; then
    printf 'error: check-ratchet requires --baseline and --raw\n' >&2
    exit 2
  fi
  if [[ ! -f $base_path ]]; then
    printf 'error: baseline coverage file not found: %s\n' "$base_path" >&2
    exit 2
  fi
  if [[ ! -f $raw_path ]]; then
    printf 'error: raw coverage summary not found: %s\n' "$raw_path" >&2
    exit 2
  fi

  local normalized=""
  if ! normalized=$(normalize_raw_summary "$raw_path" "$check_root"); then
    printf 'error: malformed raw coverage summary: %s\n' "$raw_path" >&2
    exit 2
  fi

  local dispositions_json="[]"
  local min_lines_pm=905 min_regions_pm=905 min_funcs_pm=855
  if [[ -n $pol_path && -f $pol_path ]]; then
    dispositions_json=$("$jq_bin" -c '
      (.enforcement_modes.scoped_exact_ratchet.new_file_gate.non_executable_file_dispositions // [])
      | map(.path) | unique | sort
    ' "$pol_path")
    min_lines_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_lines_permille // 905' "$pol_path")
    min_regions_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_regions_permille // 905' "$pol_path")
    min_funcs_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_functions_permille // 855' "$pol_path")
  fi

  local disk_paths_json="[]"
  if [[ -d "$check_root/crates" ]]; then
    local found_paths=""
    found_paths=$(
      cd "$check_root"
      find crates -type f -name '*.rs'
    )
    if [[ -n $found_paths ]]; then
      # shellcheck disable=SC2016
      disk_paths_json=$(printf '%s\n' "$found_paths" | "$jq_bin" -Rs '
        split("\n")
        | map(gsub("\r$"; "") | sub("^\\./"; ""))
        | map(select(test("^crates/[^/]+/src/.+\\.rs$")))
        | map(select(startswith("crates/frost-test-support/") | not))
        | unique | sort
      ')
    fi
  fi

  # shellcheck disable=SC2016
  if ! printf '%s\n' "$normalized" | "$jq_bin" -e \
    --slurpfile b "$base_path" \
    --argjson disk_paths "$disk_paths_json" \
    --argjson dispositions "$dispositions_json" \
    --argjson min_lines_pm "$min_lines_pm" \
    --argjson min_regions_pm "$min_regions_pm" \
    --argjson min_funcs_pm "$min_funcs_pm" '
    ($b[0]) as $base | . as $cand |
    def is_int($v): (($v | type) == "number") and (($v | floor) == $v);
    def check_base_metric($m; $name):
      if ($m | type) != "object" then
        error("baseline missing metric " + $name)
      elif (is_int($m.count) | not) or (is_int($m.covered) | not) then
        error("baseline non-integer count or covered for " + $name)
      elif ($m.count <= 0) or ($m.covered < 0) or ($m.covered > $m.count) then
        error("baseline invalid bounds for " + $name)
      elif (($m | has("percent")) and (($m.percent | type) != "number")) then
        error("baseline malformed percent type for " + $name)
      else true end;
    def ratio_ok($bm; $cm; $name):
      if ($cm.count <= 0) then
        ["candidate total " + $name + " denominator is zero"]
      elif (($cm.covered * $bm.count) < ($bm.covered * $cm.count)) then
        ["total " + $name + " regressed (" + ($cm.covered|tostring) + "/" + ($cm.count|tostring)
         + " < baseline " + ($bm.covered|tostring) + "/" + ($bm.count|tostring) + ")"]
      else [] end;
    def check_new_file_metric($f; $m; $name; $pm):
      if ($m.count == 0) then
        if ($dispositions | index($f.path)) != null then []
        else ["new library file " + $f.path + " has zero " + $name + " denominator without explicit disposition"] end
      elif (($m.covered * 1000) < ($pm * $m.count)) then
        ["new library file " + $f.path + " below " + $name + " threshold ("
         + ($m.covered|tostring) + "/" + ($m.count|tostring) + ", require >= " + ($pm|tostring) + "/1000)"]
      else [] end;
    if ($base.totals | type) != "object" then
      error("baseline missing .totals")
    elif ($base.files | type) != "array" then
      error("baseline missing .files array")
    elif (check_base_metric($base.totals.lines; "lines")
          and check_base_metric($base.totals.regions; "regions")
          and check_base_metric($base.totals.functions; "functions")) | not then
      error("invalid baseline totals")
    else
      ([$base.files[].path] | unique | sort) as $base_paths |
      ([$cand.files[].path] | unique | sort) as $cand_paths |
      (
        ratio_ok($base.totals.lines; $cand.totals.lines; "lines")
        + ratio_ok($base.totals.regions; $cand.totals.regions; "regions")
        + ratio_ok($base.totals.functions; $cand.totals.functions; "functions")
      ) as $total_errs |
      (
        [ $disk_paths[] as $p
          | select(($dispositions | index($p)) == null)
          | select(($cand_paths | index($p)) == null)
          | "missing mapped coverage for eligible library source file: " + $p
        ]
      ) as $missing_errs |
      (
        [ $cand.files[] as $f
          | select(($base_paths | index($f.path)) == null)
          | (
              check_new_file_metric($f; $f.summary.lines; "lines"; $min_lines_pm)
              + check_new_file_metric($f; $f.summary.regions; "regions"; $min_regions_pm)
              + check_new_file_metric($f; $f.summary.functions; "functions"; $min_funcs_pm)
            )
        ] | flatten
      ) as $new_file_errs |
      ($total_errs + $missing_errs + $new_file_errs) as $errs |
      if ($errs | length) > 0 then
        error($errs | join("; "))
      else
        true
      end
    end
  ' >/dev/null; then
    exit 1
  fi
  return 0
}

cmd_validate_workspace() {
  require_tool "$jq_bin"
  local raw_path="" out_path="" target_override="" toolchain_override=""
  local tool_exit=0 argv_json="[]" tree_file="" graph_json_arg="" require_clean=0
  while (($# > 0)); do
    case $1 in
      --raw)
        (($# >= 2)) || {
          printf 'error: --raw requires a value\n' >&2
          exit 2
        }
        raw_path=$2
        shift 2
        ;;
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --target)
        (($# >= 2)) || {
          printf 'error: --target requires a value\n' >&2
          exit 2
        }
        target_override=$2
        shift 2
        ;;
      --toolchain)
        (($# >= 2)) || {
          printf 'error: --toolchain requires a value\n' >&2
          exit 2
        }
        toolchain_override=$2
        shift 2
        ;;
      --tool-exit)
        (($# >= 2)) || {
          printf 'error: --tool-exit requires a value\n' >&2
          exit 2
        }
        tool_exit=$2
        shift 2
        ;;
      --argv-json)
        (($# >= 2)) || {
          printf 'error: --argv-json requires a value\n' >&2
          exit 2
        }
        argv_json=$2
        shift 2
        ;;
      --tree-file)
        (($# >= 2)) || {
          printf 'error: --tree-file requires a value\n' >&2
          exit 2
        }
        tree_file=$2
        shift 2
        ;;
      --resolved-graph-json)
        (($# >= 2)) || {
          printf 'error: --resolved-graph-json requires a value\n' >&2
          exit 2
        }
        graph_json_arg=$2
        shift 2
        ;;
      --require-clean)
        require_clean=1
        shift
        ;;
      *)
        printf 'error: unknown validate-workspace option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ -z $raw_path || -z $out_path ]]; then
    printf 'error: validate-workspace requires --raw and --output\n' >&2
    exit 2
  fi
  if [[ ! -f $raw_path ]]; then
    printf 'error: raw workspace summary not found: %s\n' "$raw_path" >&2
    exit 2
  fi

  validate_llvm_pair
  collect_env_metadata "$toolchain_override"
  if [[ -n $target_override ]]; then
    effective_target=$target_override
  fi

  if ((require_clean == 1)) && [[ $source_dirty == true ]]; then
    printf 'error: workspace observation promotion requires a clean source tree\n' >&2
    exit 4
  fi

  local normalized=""
  if ! normalized=$(normalize_raw_summary "$raw_path" "$root"); then
    printf 'error: malformed workspace coverage summary: %s\n' "$raw_path" >&2
    exit 2
  fi

  # Workspace observations require positive lines, regions, and functions denominators.
  # shellcheck disable=SC2016
  if ! printf '%s\n' "$normalized" | "$jq_bin" -e '
    (.totals.lines.count > 0) and (.totals.regions.count > 0) and (.totals.functions.count > 0)
  ' >/dev/null; then
    printf 'error: workspace coverage summary has zero lines, regions, or functions denominator\n' >&2
    exit 3
  fi

  local graph_json=""
  if [[ -n $graph_json_arg ]]; then
    if ! graph_json=$(printf '%s\n' "$graph_json_arg" | "$jq_bin" -e '
      if (type == "array" and length > 0) then
        map({pkg: .pkg, version: .version, features: ((.features // []) | unique | sort)})
        | unique | sort_by(.pkg, .version, (.features | join(",")))
      else error("resolved_feature_graph must be a non-empty array") end
    '); then
      printf 'error: invalid --resolved-graph-json\n' >&2
      exit 2
    fi
  elif [[ -n $tree_file ]]; then
    if [[ ! -f $tree_file ]]; then
      printf 'error: tree file not found: %s\n' "$tree_file" >&2
      exit 2
    fi
    local tree_raw=""
    tree_raw=$(cat "$tree_file")
    if ! graph_json=$(parse_cargo_tree_graph "workspace" "$tree_raw"); then
      printf 'error: failed to parse workspace cargo tree file: %s\n' "$tree_file" >&2
      exit 4
    fi
  else
    require_tool "$cargo_bin"
    local tree_out=""
    if ! tree_out=$(cd "$root" && CARGO_TERM_COLOR=never "$cargo_bin" tree \
      --workspace --all-features --locked --target "$effective_target" \
      -e normal --prefix none -f '{p} [{f}]'); then
      printf 'error: cargo tree failed while normalizing workspace coverage\n' >&2
      exit 4
    fi
    if ! graph_json=$(parse_cargo_tree_graph "workspace" "$tree_out"); then
      printf 'error: failed to parse workspace cargo tree output\n' >&2
      exit 4
    fi
  fi

  local raw_sha="" files_json="" denom_fp=""
  raw_sha=$(sha256_file "$raw_path")
  files_json=$(printf '%s\n' "$normalized" | "$jq_bin" -c '.files')
  denom_fp=$(compute_denominator_fingerprint "$files_json")

  mkdir -p "$(dirname "$out_path")"
  # shellcheck disable=SC2016
  printf '%s\n' "$normalized" | "$jq_bin" \
    --arg schema "frost-coverage-observation/v2" \
    --arg kind "workspace" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg host "$host_triple" \
    --arg target "$effective_target" \
    --arg rustc_verbose "$rustc_verbose" \
    --arg rustc_release "$rustc_release" \
    --arg rustc_commit "$rustc_commit" \
    --arg cargo_version "$cargo_version" \
    --arg cargo_llvm_cov_version "$cargo_llvm_cov_version" \
    --arg llvm_pair_scope "$llvm_pair_scope" \
    --arg llvm_cov_version "$llvm_cov_version" \
    --arg llvm_profdata_version "$llvm_profdata_version" \
    --argjson argv "$argv_json" \
    --arg ignore "$ignore_regex" \
    --argjson graph "$graph_json" \
    --arg denom_fp "$denom_fp" \
    --arg raw_path "$raw_path" \
    --arg raw_sha "$raw_sha" \
    --arg imm_name "source-summary-${raw_sha}.json" \
    --argjson tool_exit "$tool_exit" \
    '{
      schema: $schema,
      kind: $kind,
      profile: "workspace-all-features",
      status: "measured",
      reason: null,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      host: $host,
      target: $target,
      rustc_verbose: $rustc_verbose,
      rustc_release: $rustc_release,
      rustc_commit: $rustc_commit,
      cargo_version: $cargo_version,
      cargo_llvm_cov_version: $cargo_llvm_cov_version,
      llvm_pair_scope: $llvm_pair_scope,
      llvm_cov_version: $llvm_cov_version,
      llvm_profdata_version: $llvm_profdata_version,
      argv: $argv,
      effective_features: ["all-features"],
      executed_test_selector: "workspace-default",
      executed_test_count: null,
      report_packages: ["workspace-library-crates"],
      ignore_filename_regex: $ignore,
      resolved_feature_graph: $graph,
      denominator_fingerprint: $denom_fp,
      totals: .totals,
      files: .files,
      raw_artifact: {
        path: $raw_path,
        sha256: $raw_sha,
        immutable_archive_name: $imm_name
      },
      tool_exit_code: $tool_exit
    }' >"$out_path"
  return 0
}

cmd_validate_branch() {
  require_tool "$jq_bin"
  local raw_path="" out_path="" target_override="" toolchain_override=""
  local tool_exit=0 argv_json="[]" tree_file="" graph_json_arg=""
  while (($# > 0)); do
    case $1 in
      --raw)
        (($# >= 2)) || {
          printf 'error: --raw requires a value\n' >&2
          exit 2
        }
        raw_path=$2
        shift 2
        ;;
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --target)
        (($# >= 2)) || {
          printf 'error: --target requires a value\n' >&2
          exit 2
        }
        target_override=$2
        shift 2
        ;;
      --toolchain)
        (($# >= 2)) || {
          printf 'error: --toolchain requires a value\n' >&2
          exit 2
        }
        toolchain_override=$2
        shift 2
        ;;
      --tool-exit)
        (($# >= 2)) || {
          printf 'error: --tool-exit requires a value\n' >&2
          exit 2
        }
        tool_exit=$2
        shift 2
        ;;
      --argv-json)
        (($# >= 2)) || {
          printf 'error: --argv-json requires a value\n' >&2
          exit 2
        }
        argv_json=$2
        shift 2
        ;;
      --tree-file)
        (($# >= 2)) || {
          printf 'error: --tree-file requires a value\n' >&2
          exit 2
        }
        tree_file=$2
        shift 2
        ;;
      --resolved-graph-json)
        (($# >= 2)) || {
          printf 'error: --resolved-graph-json requires a value\n' >&2
          exit 2
        }
        graph_json_arg=$2
        shift 2
        ;;
      *)
        printf 'error: unknown validate-branch option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ -z $raw_path || -z $out_path ]]; then
    printf 'error: validate-branch requires --raw and --output\n' >&2
    exit 2
  fi
  if [[ ! -f $raw_path ]]; then
    printf 'error: raw branch summary not found: %s\n' "$raw_path" >&2
    exit 2
  fi

  validate_llvm_pair
  collect_env_metadata "${toolchain_override:-$nightly_toolchain}"
  if [[ -n $target_override ]]; then
    effective_target=$target_override
  fi

  local normalized=""
  if ! normalized=$(normalize_raw_summary "$raw_path" "$root"); then
    printf 'error: malformed branch coverage summary: %s\n' "$raw_path" >&2
    exit 2
  fi

  local raw_sha="" branch_count=0 status="measured" reason_json="null" rc=0
  raw_sha=$(sha256_file "$raw_path")
  branch_count=$(printf '%s\n' "$normalized" | "$jq_bin" -r '.totals.branches.count')
  if ((branch_count == 0)); then
    status="unmeasured"
    reason_json='"zero_branch_denominator"'
    rc=3
  fi

  local graph_json="null"
  if [[ -n $graph_json_arg ]]; then
    if ! graph_json=$(printf '%s\n' "$graph_json_arg" | "$jq_bin" -e '
      if (type == "array" and length > 0) then
        map({pkg: .pkg, version: .version, features: ((.features // []) | unique | sort)})
        | unique | sort_by(.pkg, .version, (.features | join(",")))
      else error("resolved_feature_graph must be a non-empty array") end
    '); then
      printf 'error: invalid --resolved-graph-json\n' >&2
      exit 2
    fi
  elif [[ -n $tree_file ]]; then
    if [[ ! -f $tree_file ]]; then
      printf 'error: tree file not found: %s\n' "$tree_file" >&2
      exit 2
    fi
    local tree_raw=""
    tree_raw=$(cat "$tree_file")
    if ! graph_json=$(parse_cargo_tree_graph "branch" "$tree_raw"); then
      printf 'error: failed to parse branch cargo tree file: %s\n' "$tree_file" >&2
      exit 4
    fi
  fi

  local files_json="" denom_fp=""
  files_json=$(printf '%s\n' "$normalized" | "$jq_bin" -c '.files')
  denom_fp=$(compute_denominator_fingerprint "$files_json")

  mkdir -p "$(dirname "$out_path")"
  # shellcheck disable=SC2016
  printf '%s\n' "$normalized" | "$jq_bin" \
    --arg schema "frost-coverage-observation/v2" \
    --arg kind "branch" \
    --arg status "$status" \
    --argjson reason "$reason_json" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg host "$host_triple" \
    --arg target "$effective_target" \
    --arg rustc_verbose "$rustc_verbose" \
    --arg rustc_release "$rustc_release" \
    --arg rustc_commit "$rustc_commit" \
    --arg cargo_version "$cargo_version" \
    --arg cargo_llvm_cov_version "$cargo_llvm_cov_version" \
    --arg llvm_pair_scope "$llvm_pair_scope" \
    --arg llvm_cov_version "$llvm_cov_version" \
    --arg llvm_profdata_version "$llvm_profdata_version" \
    --argjson argv "$argv_json" \
    --arg ignore "$ignore_regex" \
    --argjson graph "$graph_json" \
    --arg denom_fp "$denom_fp" \
    --arg raw_path "$raw_path" \
    --arg raw_sha "$raw_sha" \
    --arg imm_name "branch-summary-${raw_sha}.json" \
    --argjson tool_exit "$tool_exit" \
    '{
      schema: $schema,
      kind: $kind,
      profile: "all-features-branch",
      status: $status,
      reason: $reason,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      host: $host,
      target: $target,
      rustc_verbose: $rustc_verbose,
      rustc_release: $rustc_release,
      rustc_commit: $rustc_commit,
      cargo_version: $cargo_version,
      cargo_llvm_cov_version: $cargo_llvm_cov_version,
      llvm_pair_scope: $llvm_pair_scope,
      llvm_cov_version: $llvm_cov_version,
      llvm_profdata_version: $llvm_profdata_version,
      argv: $argv,
      effective_features: ["all-features"],
      executed_test_selector: "workspace-default",
      executed_test_count: null,
      report_packages: ["workspace-library-crates"],
      ignore_filename_regex: $ignore,
      resolved_feature_graph: $graph,
      denominator_fingerprint: $denom_fp,
      totals: .totals,
      files: .files,
      raw_artifact: {
        path: $raw_path,
        sha256: $raw_sha,
        immutable_archive_name: $imm_name
      },
      tool_exit_code: $tool_exit
    }' >"$out_path"

  if ((rc != 0)); then
    printf 'error: branch coverage denominator is zero (branches.count == 0); raw summary preserved at %s\n' "$raw_path" >&2
  fi
  return "$rc"
}

cmd_branch() {
  require_tool "$jq_bin"
  require_tool "$cargo_bin"
  local out_dir=${COVERAGE_OUTPUT_DIR:-"$root/target/coverage"}
  local target_dir=${COVERAGE_BRANCH_TARGET_DIR:-"$root/target/coverage-branch"}
  while (($# > 0)); do
    case $1 in
      --output-dir)
        (($# >= 2)) || {
          printf 'error: --output-dir requires a value\n' >&2
          exit 2
        }
        out_dir=$2
        shift 2
        ;;
      --target-dir)
        (($# >= 2)) || {
          printf 'error: --target-dir requires a value\n' >&2
          exit 2
        }
        target_dir=$2
        shift 2
        ;;
      *)
        printf 'error: unknown branch option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  validate_llvm_pair
  collect_env_metadata "$nightly_toolchain"
  mkdir -p "$out_dir" "$target_dir"

  local raw_out="$out_dir/branch-summary.json"
  local obs_out="$out_dir/branch-observation.json"
  local cmd=(
    "$cargo_bin" "+$nightly_toolchain" llvm-cov
    --branch --workspace --all-features --locked
    --target "$effective_target"
    --json --summary-only
    --ignore-filename-regex "$ignore_regex"
    --output-path "$raw_out"
  )
  local argv_json=""
  argv_json=$(json_array_from_args "${cmd[@]}")

  local rc=0
  if (
    cd "$root"
    unset RUSTC_BOOTSTRAP RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
    RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER="" KACHE_DISABLED=1 \
      CARGO_TARGET_DIR="$target_dir" "${cmd[@]}"
  ); then
    rc=0
  else
    rc=$?
  fi

  if ((rc != 0)); then
    local raw_sha_json="null"
    if [[ -f $raw_out ]]; then
      local sha=""
      sha=$(sha256_file "$raw_out")
      raw_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
    fi
    # shellcheck disable=SC2016
    "$jq_bin" -n \
      --arg schema "frost-coverage-observation/v2" \
      --arg kind "branch" \
      --arg rev "$source_revision" \
      --argjson dirty "$source_dirty" \
      --arg observed_at "$observed_at" \
      --arg host "$host_triple" \
      --arg target "$effective_target" \
      --arg rustc_verbose "$rustc_verbose" \
      --arg rustc_release "$rustc_release" \
      --arg rustc_commit "$rustc_commit" \
      --arg cargo_version "$cargo_version" \
      --arg cargo_llvm_cov_version "$cargo_llvm_cov_version" \
      --arg llvm_pair_scope "$llvm_pair_scope" \
      --arg llvm_cov_version "$llvm_cov_version" \
      --arg llvm_profdata_version "$llvm_profdata_version" \
      --argjson argv "$argv_json" \
      --arg ignore "$ignore_regex" \
      --arg raw_path "$raw_out" \
      --argjson raw_sha "$raw_sha_json" \
      --argjson tool_exit "$rc" \
      '{
        schema: $schema,
        kind: $kind,
        profile: "all-features-branch",
        status: "tool_failed",
        reason: "cargo_llvm_cov_failed",
        source_revision: $rev,
        source_dirty: $dirty,
        observed_at: $observed_at,
        host: $host,
        target: $target,
        rustc_verbose: $rustc_verbose,
        rustc_release: $rustc_release,
        rustc_commit: $rustc_commit,
        cargo_version: $cargo_version,
        cargo_llvm_cov_version: $cargo_llvm_cov_version,
        llvm_pair_scope: $llvm_pair_scope,
        llvm_cov_version: $llvm_cov_version,
        llvm_profdata_version: $llvm_profdata_version,
        argv: $argv,
        effective_features: ["all-features"],
        executed_test_selector: "workspace-default",
        executed_test_count: null,
        report_packages: ["workspace-library-crates"],
        ignore_filename_regex: $ignore,
        resolved_feature_graph: null,
        denominator_fingerprint: null,
        totals: null,
        files: [],
        raw_artifact: {
          path: $raw_path,
          sha256: $raw_sha
        },
        tool_exit_code: $tool_exit
      }' >"$obs_out"
    printf 'error: branch coverage command failed with exit %s; raw output preserved when present\n' "$rc" >&2
    return "$rc"
  fi

  local tree_file="$out_dir/branch-cargo-tree.txt"
  if (cd "$root" && CARGO_TERM_COLOR=never "$cargo_bin" tree \
    --workspace --all-features --locked --target "$effective_target" \
    -e normal --prefix none -f '{p} [{f}]' >"$tree_file"); then
    cmd_validate_branch \
      --raw "$raw_out" \
      --output "$obs_out" \
      --target "$effective_target" \
      --toolchain "$nightly_toolchain" \
      --tool-exit 0 \
      --argv-json "$argv_json" \
      --tree-file "$tree_file"
  else
    printf 'error: cargo tree failed for branch observation\n' >&2
    return 4
  fi
}

validate_profile_tree() {
  local profile_name=$1
  local tree_output=$2
  local report_pkgs_json=$3
  local req_engines_json=$4
  local exercised_engines_json=$5
  local forbid_feats_json=$6

  local parsed_nodes=""
  if ! parsed_nodes=$(parse_cargo_tree_graph "profile $profile_name" "$tree_output"); then
    return 1
  fi

  # shellcheck disable=SC2016
  printf '%s\n' "$parsed_nodes" | "$jq_bin" \
    --arg profile "$profile_name" \
    --argjson allowed_pkgs "$report_pkgs_json" \
    --argjson req_engines "$req_engines_json" \
    --argjson exercised_engines "$exercised_engines_json" \
    --argjson forbid_feats "$forbid_feats_json" '
    . as $nodes |
    ([$nodes[].pkg] | unique) as $seen_pkgs |
    (
      (if ($seen_pkgs | index("frost-collections")) == null then
         ["profile " + $profile + " resolved graph missing facade frost-collections"]
       else [] end)
      +
      ([ ($req_engines + $exercised_engines | unique)[] as $req
         | select(($seen_pkgs | index($req)) == null)
         | "profile " + $profile + " resolved graph missing required engine " + $req
      ])
      +
      ([ $nodes[]
         | select((.pkg | startswith("frost-")) and .pkg != "frost-test-support")
         | . as $n |
         (if ($allowed_pkgs | index($n.pkg)) == null then
            ["profile " + $profile + " resolved unexpected Frost package " + $n.pkg]
          else [] end)
         +
         ([ $n.features[] | select(. as $f | ($forbid_feats | index($f)) != null)
            | "profile " + $profile + " enabled forbidden feature " + . + " on " + $n.pkg ])
      ] | flatten)
    ) as $errors |
    if ($errors | length) > 0 then
      error($errors | join("; "))
    else
      $nodes
    end
  '
}

parse_passed_tests() {
  local log_path=$1
  "$jq_bin" -Rs '
    [ split("\n")[]
      | capture("test result: ok\\. (?<n>[0-9]+) passed;")
      | (.n | tonumber)
    ] | add // 0
  ' "$log_path"
}

cmd_profile() {
  require_tool "$jq_bin"
  require_tool "$cargo_bin"
  if (($# < 1)); then
    printf 'error: profile requires a profile name\n' >&2
    exit 2
  fi
  local profile_name=$1
  shift
  local out_root=${COVERAGE_PROFILES_OUTPUT_DIR:-"$root/target/coverage-profiles"}
  local target_root=${COVERAGE_PROFILES_TARGET_DIR:-"$root/target/coverage-profiles-target"}
  while (($# > 0)); do
    case $1 in
      --output-dir)
        (($# >= 2)) || {
          printf 'error: --output-dir requires a value\n' >&2
          exit 2
        }
        out_root=$2
        shift 2
        ;;
      --target-dir)
        (($# >= 2)) || {
          printf 'error: --target-dir requires a value\n' >&2
          exit 2
        }
        target_root=$2
        shift 2
        ;;
      *)
        printf 'error: unknown profile option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ ! -f $policy_file ]]; then
    printf 'error: coverage policy not found: %s\n' "$policy_file" >&2
    exit 2
  fi

  if ! cmd_list_profiles >/dev/null; then
    exit 2
  fi

  local row_json=""
  # shellcheck disable=SC2016
  if ! row_json=$("$jq_bin" -er --arg name "$profile_name" '
    [.isolated_profiles.profiles[] | select(.name == $name)]
    | if length == 1 then .[0] else error("unknown or duplicate profile") end
  ' "$policy_file" 2>/dev/null); then
    printf 'error: unknown coverage profile: %s\n' "$profile_name" >&2
    exit 2
  fi

  validate_llvm_pair
  collect_env_metadata ""

  local facade_feature="" probe_filter="" report_pkgs_json="" req_engines_json="" exercised_engines_json="" forbid_feats_json=""
  facade_feature=$(printf '%s\n' "$row_json" | "$jq_bin" -r '.facade_feature // ""')
  probe_filter=$(printf '%s\n' "$row_json" | "$jq_bin" -r '.probe_filter')
  report_pkgs_json=$(printf '%s\n' "$row_json" | "$jq_bin" -c '.report_packages')
  req_engines_json=$(printf '%s\n' "$row_json" | "$jq_bin" -c '.required_engine_packages')
  exercised_engines_json=$(printf '%s\n' "$row_json" | "$jq_bin" -c '(.exercised_engine_packages // .required_engine_packages)')
  forbid_feats_json=$(printf '%s\n' "$row_json" | "$jq_bin" -c '.forbid_frost_features')

  local row_out="$out_root/$profile_name"
  local row_target="$target_root/$profile_name"
  mkdir -p "$row_out" "$row_target"

  local tree_cmd=(
    "$cargo_bin" tree
    -p frost-collections --locked
    --target "$effective_target"
    --no-default-features
    -e "normal,build,dev"
    --prefix none
    -f '{p} [{f}]'
  )
  if [[ -n $facade_feature ]]; then
    tree_cmd+=(--features "$facade_feature")
  fi

  local tree_out=""
  if ! tree_out=$(cd "$root" && CARGO_TERM_COLOR=never "${tree_cmd[@]}"); then
    printf 'error: cargo tree failed for profile %s\n' "$profile_name" >&2
    exit 4
  fi

  local graph_json=""
  if ! graph_json=$(validate_profile_tree "$profile_name" "$tree_out" "$report_pkgs_json" "$req_engines_json" "$exercised_engines_json" "$forbid_feats_json"); then
    printf 'error: feature-graph isolation check failed for profile %s\n' "$profile_name" >&2
    exit 4
  fi

  local members_raw=""
  if ! members_raw=$("$jq_bin" -er '
    if (.isolated_profiles.all_workspace_members | type) != "array" or (.isolated_profiles.all_workspace_members | length) == 0 then
      error("coverage policy missing all_workspace_members")
    elif any(.isolated_profiles.all_workspace_members[]; (type != "string") or (length == 0)) then
      error("coverage policy contains invalid workspace member entry")
    elif (.isolated_profiles.all_workspace_members | index("frost-collections")) == null then
      error("coverage policy all_workspace_members missing frost-collections")
    else
      .isolated_profiles.all_workspace_members[]
    end
  ' "$policy_file"); then
    printf 'error: invalid all_workspace_members in coverage policy: %s\n' "$policy_file" >&2
    exit 2
  fi
  local all_members=()
  local member=""
  while IFS= read -r member; do
    member=${member%$'\r'}
    [[ -n $member ]] && all_members+=("$member")
  done <<<"$members_raw"

  local raw_out="$row_out/source-summary.json"
  local obs_out="$row_out/observation.json"
  local test_log="$row_out/test-output.log"

  local cov_cmd=(
    "$cargo_bin" llvm-cov
    --workspace --locked --no-default-features
    --target "$effective_target"
    --test coverage_profiles
    --json --summary-only
    --ignore-filename-regex "$ignore_regex"
    --output-path "$raw_out"
  )
  local m=""
  for m in "${all_members[@]}"; do
    if [[ $m != frost-collections ]]; then
      cov_cmd+=(--exclude-from-test "$m")
    fi
    # shellcheck disable=SC2016
    if ! printf '%s\n' "$report_pkgs_json" | "$jq_bin" -e --arg pkg "$m" 'index($pkg) != null' >/dev/null; then
      cov_cmd+=(--exclude-from-report "$m")
    fi
  done
  if [[ -n $facade_feature ]]; then
    cov_cmd+=(--features "frost-collections/$facade_feature")
  fi
  cov_cmd+=(-- "$probe_filter" --exact)

  local argv_json="" eff_feats_json="[]"
  argv_json=$(json_array_from_args "${cov_cmd[@]}")
  if [[ -n $facade_feature ]]; then
    eff_feats_json=$(printf '%s\n' "frost-collections/$facade_feature" | "$jq_bin" -R . | "$jq_bin" -s .)
  fi

  local rc=0
  if (
    cd "$root"
    unset RUSTC_BOOTSTRAP RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
    RUSTC_WRAPPER="" RUSTC_WORKSPACE_WRAPPER="" KACHE_DISABLED=1 \
      CARGO_TARGET_DIR="$row_target" "${cov_cmd[@]}" >"$test_log" 2>&1
  ); then
    rc=0
  else
    rc=$?
  fi

  if ((rc != 0)); then
    local raw_sha_json="null"
    if [[ -f $raw_out ]]; then
      local sha=""
      sha=$(sha256_file "$raw_out")
      raw_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
    fi
    # shellcheck disable=SC2016
    "$jq_bin" -n \
      --arg schema "frost-coverage-observation/v2" \
      --arg kind "profile" \
      --arg profile "$profile_name" \
      --arg rev "$source_revision" \
      --argjson dirty "$source_dirty" \
      --arg observed_at "$observed_at" \
      --arg host "$host_triple" \
      --arg target "$effective_target" \
      --arg rustc_verbose "$rustc_verbose" \
      --arg rustc_release "$rustc_release" \
      --arg rustc_commit "$rustc_commit" \
      --arg cargo_version "$cargo_version" \
      --arg cargo_llvm_cov_version "$cargo_llvm_cov_version" \
      --arg llvm_pair_scope "$llvm_pair_scope" \
      --arg llvm_cov_version "$llvm_cov_version" \
      --arg llvm_profdata_version "$llvm_profdata_version" \
      --argjson argv "$argv_json" \
      --argjson eff_feats "$eff_feats_json" \
      --arg selector "$probe_filter" \
      --argjson report_pkgs "$report_pkgs_json" \
      --arg ignore "$ignore_regex" \
      --argjson graph "$graph_json" \
      --arg raw_path "$raw_out" \
      --argjson raw_sha "$raw_sha_json" \
      --argjson tool_exit "$rc" \
      '{
        schema: $schema,
        kind: $kind,
        profile: $profile,
        status: "tool_failed",
        reason: "cargo_llvm_cov_failed",
        source_revision: $rev,
        source_dirty: $dirty,
        observed_at: $observed_at,
        host: $host,
        target: $target,
        rustc_verbose: $rustc_verbose,
        rustc_release: $rustc_release,
        rustc_commit: $rustc_commit,
        cargo_version: $cargo_version,
        cargo_llvm_cov_version: $cargo_llvm_cov_version,
        llvm_pair_scope: $llvm_pair_scope,
        llvm_cov_version: $llvm_cov_version,
        llvm_profdata_version: $llvm_profdata_version,
        argv: $argv,
        effective_features: $eff_feats,
        executed_test_selector: $selector,
        executed_test_count: 0,
        report_packages: $report_pkgs,
        ignore_filename_regex: $ignore,
        resolved_feature_graph: $graph,
        denominator_fingerprint: null,
        totals: null,
        files: [],
        raw_artifact: {
          path: $raw_path,
          sha256: $raw_sha
        },
        tool_exit_code: $tool_exit
      }' >"$obs_out"
    printf 'error: profile %s coverage run failed (exit %s); inspect %s\n' "$profile_name" "$rc" "$test_log" >&2
    return "$rc"
  fi

  local passed_count=0
  passed_count=$(parse_passed_tests "$test_log")
  if ((passed_count < 1)); then
    printf 'error: profile %s executed zero passing tests (selector: %s)\n' "$profile_name" "$probe_filter" >&2
    exit 5
  fi

  if [[ ! -f $raw_out ]]; then
    printf 'error: profile %s did not emit %s\n' "$profile_name" "$raw_out" >&2
    exit 2
  fi

  local normalized=""
  if ! normalized=$(normalize_raw_summary "$raw_out" "$root"); then
    printf 'error: profile %s emitted malformed coverage summary\n' "$profile_name" >&2
    exit 2
  fi

  # shellcheck disable=SC2016
  if ! printf '%s\n' "$normalized" | "$jq_bin" -e \
    --arg profile "$profile_name" \
    --argjson allowed_pkgs "$report_pkgs_json" \
    --argjson req_engines "$req_engines_json" \
    --argjson exercised_engines "$exercised_engines_json" '
    ([ .files[].path
       | if test("^crates/[^/]+/src/.+\\.rs$") then
           (capture("^crates/(?<pkg>[^/]+)/src/").pkg) as $pkg |
           if ($allowed_pkgs | index($pkg)) == null then
             "unexpected mapped package " + $pkg + " in " + .
           else empty end
         else
           "unexpected mapped path outside crates/<pkg>/src/: " + .
         end
    ]) as $bad_paths |
    ([ $req_engines[] as $req |
       select(
         any(.files[];
           (.path | startswith("crates/" + $req + "/src/")) and (.summary.lines.count > 0)
         ) | not
       ) | "missing mapped library source for required engine " + $req
    ]) as $missing_engines |
    ([ $exercised_engines[] as $ex |
       select(
         any(.files[];
           (.path | startswith("crates/" + $ex + "/src/")) and (.summary.lines.covered > 0)
         ) | not
       ) | "zero covered lines for exercised engine " + $ex
    ]) as $unexercised_engines |
    ($bad_paths + $missing_engines + $unexercised_engines) as $errs |
    if ($errs | length) > 0 then
      error("profile " + $profile + ": " + ($errs | join("; ")))
    else true end
  ' >/dev/null; then
    exit 6
  fi

  local raw_sha="" files_json="" denom_fp=""
  raw_sha=$(sha256_file "$raw_out")
  files_json=$(printf '%s\n' "$normalized" | "$jq_bin" -c '.files')
  denom_fp=$(compute_denominator_fingerprint "$files_json")

  # shellcheck disable=SC2016
  printf '%s\n' "$normalized" | "$jq_bin" \
    --arg schema "frost-coverage-observation/v2" \
    --arg kind "profile" \
    --arg profile "$profile_name" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg host "$host_triple" \
    --arg target "$effective_target" \
    --arg rustc_verbose "$rustc_verbose" \
    --arg rustc_release "$rustc_release" \
    --arg rustc_commit "$rustc_commit" \
    --arg cargo_version "$cargo_version" \
    --arg cargo_llvm_cov_version "$cargo_llvm_cov_version" \
    --arg llvm_pair_scope "$llvm_pair_scope" \
    --arg llvm_cov_version "$llvm_cov_version" \
    --arg llvm_profdata_version "$llvm_profdata_version" \
    --argjson argv "$argv_json" \
    --argjson eff_feats "$eff_feats_json" \
    --arg selector "$probe_filter" \
    --argjson executed_count "$passed_count" \
    --argjson report_pkgs "$report_pkgs_json" \
    --arg ignore "$ignore_regex" \
    --argjson graph "$graph_json" \
    --arg denom_fp "$denom_fp" \
    --arg raw_path "$raw_out" \
    --arg raw_sha "$raw_sha" \
    '{
      schema: $schema,
      kind: $kind,
      profile: $profile,
      status: "measured",
      reason: null,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      host: $host,
      target: $target,
      rustc_verbose: $rustc_verbose,
      rustc_release: $rustc_release,
      rustc_commit: $rustc_commit,
      cargo_version: $cargo_version,
      cargo_llvm_cov_version: $cargo_llvm_cov_version,
      llvm_pair_scope: $llvm_pair_scope,
      llvm_cov_version: $llvm_cov_version,
      llvm_profdata_version: $llvm_profdata_version,
      argv: $argv,
      effective_features: $eff_feats,
      executed_test_selector: $selector,
      executed_test_count: $executed_count,
      report_packages: $report_pkgs,
      ignore_filename_regex: $ignore,
      resolved_feature_graph: $graph,
      denominator_fingerprint: $denom_fp,
      totals: .totals,
      files: .files,
      raw_artifact: {
        path: $raw_path,
        sha256: $raw_sha
      },
      tool_exit_code: 0
    }' >"$obs_out"
}

cmd_profiles() {
  local extra_args=("$@")
  if [[ -n ${COVERAGE_PROFILE:-} ]]; then
    cmd_profile "$COVERAGE_PROFILE" ${extra_args[@]+"${extra_args[@]}"}
    return
  fi
  local profile_lines="" rc=0
  if profile_lines=$(cmd_list_profiles); then
    :
  else
    rc=$?
    return "$rc"
  fi
  local profiles=()
  local name=""
  while IFS= read -r name; do
    name=${name%$'\r'}
    [[ -n $name ]] && profiles+=("$name")
  done <<<"$profile_lines"
  if ((${#profiles[@]} != 10)); then
    printf 'error: expected exactly 10 canonical coverage profiles, got %d\n' "${#profiles[@]}" >&2
    return 2
  fi
  local p=""
  for p in "${profiles[@]}"; do
    cmd_profile "$p" ${extra_args[@]+"${extra_args[@]}"}
  done
}

cmd_compare() {
  require_tool "$jq_bin"
  local allow_denom_delta=false
  local pol_path="$policy_file"
  local positional=()
  while (($# > 0)); do
    case $1 in
      --allow-denominator-delta)
        allow_denom_delta=true
        shift
        ;;
      --policy)
        (($# >= 2)) || {
          printf 'error: --policy requires a value\n' >&2
          exit 2
        }
        pol_path=$2
        shift 2
        ;;
      -*)
        printf 'error: unknown compare option: %s\n' "$1" >&2
        exit 2
        ;;
      *)
        positional+=("$1")
        shift
        ;;
    esac
  done

  if ((${#positional[@]} != 2)); then
    printf 'error: compare requires <baseline.json> <candidate.json>\n' >&2
    exit 2
  fi
  local base_path=${positional[0]}
  local cand_path=${positional[1]}
  if [[ ! -f $base_path || ! -f $cand_path ]]; then
    printf 'error: compare input file missing\n' >&2
    exit 2
  fi

  local dispositions_json="[]"
  local min_lines_pm=905 min_regions_pm=905 min_funcs_pm=855
  if [[ -n $pol_path && -f $pol_path ]]; then
    dispositions_json=$("$jq_bin" -c '
      (.enforcement_modes.scoped_exact_ratchet.new_file_gate.non_executable_file_dispositions // [])
      | map(.path) | unique | sort
    ' "$pol_path")
    min_lines_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_lines_permille // 905' "$pol_path")
    min_regions_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_regions_permille // 905' "$pol_path")
    min_funcs_pm=$("$jq_bin" -r '.enforcement_modes.scoped_exact_ratchet.new_file_gate.min_functions_permille // 855' "$pol_path")
  fi

  local result=""
  # shellcheck disable=SC2016
  result=$("$jq_bin" -n \
    --slurpfile b "$base_path" \
    --slurpfile c "$cand_path" \
    --argjson allow_delta "$allow_denom_delta" \
    --argjson dispositions "$dispositions_json" \
    --argjson min_lines_pm "$min_lines_pm" \
    --argjson min_regions_pm "$min_regions_pm" \
    --argjson min_funcs_pm "$min_funcs_pm" '
    ($b[0]) as $base | ($c[0]) as $cand |
    def is_int($v): (($v | type) == "number") and (($v | floor) == $v);
    def non_empty_str($v): (($v | type) == "string") and (($v | length) > 0);
    def ratio_ok($bm; $cm):
      (($bm | type) == "object") and (($cm | type) == "object")
      and is_int($bm.count) and is_int($bm.covered)
      and is_int($cm.count) and is_int($cm.covered)
      and ($bm.count > 0) and ($cm.count > 0)
      and ($bm.covered >= 0) and ($bm.covered <= $bm.count)
      and ($cm.covered >= 0) and ($cm.covered <= $cm.count)
      and (($cm.covered * $bm.count) >= ($bm.covered * $cm.count));
    def canonical_graph($g):
      if ($g | type) == "array" and ($g | length) > 0
         and all($g[]; (type == "object") and non_empty_str(.pkg) and non_empty_str(.version)) then
        ($g | map({
          pkg: .pkg,
          version: .version,
          features: ((.features // []) | unique | sort)
        }) | unique | sort_by(.pkg, .version, (.features | join(","))))
      else
        null
      end;
    def new_file_metric_ok($f; $m; $pm):
      if ($m.count == 0) then
        (($dispositions | index($f.path)) != null)
      else
        (($m.covered * 1000) >= ($pm * $m.count))
      end;
    if ($base.schema != "frost-coverage-observation/v2") or ($cand.schema != "frost-coverage-observation/v2") then
      {status: "invalid_schema", exit_code: 2}
    elif ($base.status != "measured") or ($cand.status != "measured") then
      {status: "unmeasured_input", exit_code: 3}
    elif (
      (non_empty_str($base.rustc_commit) | not) or (non_empty_str($cand.rustc_commit) | not) or
      (non_empty_str($base.cargo_llvm_cov_version) | not) or (non_empty_str($cand.cargo_llvm_cov_version) | not) or
      (non_empty_str($base.llvm_pair_scope) | not) or (non_empty_str($cand.llvm_pair_scope) | not) or
      (non_empty_str($base.llvm_cov_version) | not) or (non_empty_str($cand.llvm_cov_version) | not) or
      (non_empty_str($base.llvm_profdata_version) | not) or (non_empty_str($cand.llvm_profdata_version) | not) or
      (canonical_graph($base.resolved_feature_graph) == null) or
      (canonical_graph($cand.resolved_feature_graph) == null) or
      ($base.kind != $cand.kind) or
      ($base.profile != $cand.profile) or
      ($base.target != $cand.target) or
      ($base.rustc_commit != $cand.rustc_commit) or
      ($base.cargo_llvm_cov_version != $cand.cargo_llvm_cov_version) or
      ($base.llvm_pair_scope != $cand.llvm_pair_scope) or
      ($base.llvm_cov_version != $cand.llvm_cov_version) or
      ($base.llvm_profdata_version != $cand.llvm_profdata_version) or
      ($base.ignore_filename_regex != $cand.ignore_filename_regex) or
      ($base.effective_features != $cand.effective_features) or
      ($base.executed_test_selector != $cand.executed_test_selector) or
      ($base.report_packages != $cand.report_packages) or
      (canonical_graph($base.resolved_feature_graph) != canonical_graph($cand.resolved_feature_graph))
    ) then
      {status: "scope_mismatch", exit_code: 4}
    elif (($allow_delta | not) and ($base.denominator_fingerprint != $cand.denominator_fingerprint)) then
      {status: "denominator_mismatch", exit_code: 5}
    else
      (
        ratio_ok($base.totals.lines; $cand.totals.lines) and
        ratio_ok($base.totals.regions; $cand.totals.regions) and
        ratio_ok($base.totals.functions; $cand.totals.functions) and
        (if $base.kind == "branch" then ratio_ok($base.totals.branches; $cand.totals.branches) else true end)
      ) as $totals_ok |
      (
        if $base.kind == "workspace" then
          ((($base.files // []) | map(.path) | unique) as $base_paths |
           [ ($cand.files // [])[] as $f
             | select(($base_paths | index($f.path)) == null)
             | select(
                 (new_file_metric_ok($f; $f.summary.lines; $min_lines_pm)
                  and new_file_metric_ok($f; $f.summary.regions; $min_regions_pm)
                  and new_file_metric_ok($f; $f.summary.functions; $min_funcs_pm)) | not
               )
             | $f.path
           ])
        else [] end
      ) as $bad_new_files |
      if ($totals_ok | not) then
        {status: "regressed", exit_code: 1}
      elif ($bad_new_files | length) > 0 then
        {status: "new_file_below_threshold", failed_new_files: $bad_new_files, exit_code: 1}
      else
        {status: "passed", exit_code: 0}
      end
    end
  ')

  printf '%s\n' "$result"
  local rc=0
  rc=$(printf '%s\n' "$result" | "$jq_bin" -r '.exit_code')
  return "$rc"
}

if (($# < 1)); then
  usage
  exit 2
fi

subcmd=$1
shift
case $subcmd in
  list-profiles) cmd_list_profiles "$@" ;;
  check-ratchet) cmd_check_ratchet "$@" ;;
  validate-workspace) cmd_validate_workspace "$@" ;;
  validate-branch) cmd_validate_branch "$@" ;;
  branch) cmd_branch "$@" ;;
  profile) cmd_profile "$@" ;;
  profiles) cmd_profiles "$@" ;;
  compare) cmd_compare "$@" ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    printf 'error: unknown subcommand: %s\n' "$subcmd" >&2
    usage
    exit 2
    ;;
esac
