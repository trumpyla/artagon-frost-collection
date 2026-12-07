#!/usr/bin/env bash
# Executable, Bash 3.2+; jq, git, cmp, BSD/GNU find (-print0), mktemp, and rm on macOS/Linux.
# Writes append-only frost-receipt/v1 JSON receipts and validates all committed receipts.
set -euo pipefail
export LC_ALL=C

if ((BASH_VERSINFO[0] < 3 || (BASH_VERSINFO[0] == 3 && BASH_VERSINFO[1] < 2))); then
  printf 'Bash 3.2 or newer is required.\n' >&2
  exit 2
fi

usage() {
  cat >&2 <<'USAGE'
Usage:
  scripts/phase-receipt.sh write [--root DIR] [--phase E<n>] [--round R<n>]
    [--change SLUG] [--commit REF] [--host TRIPLE] [--rustc VER]
    [--captured-at YYYY-MM-DDTHH:MM:SSZ]
    (--gate TARGET=EXIT[|SUMMARY]... | RECEIPT_GATES_JSON=...) [--pending-ci LANE]...
  scripts/phase-receipt.sh check [--base-ref REF] [project-root]
USAGE
}

if (($# < 1)); then
  usage
  exit 2
fi

subcommand=$1
shift

jq_bin=${JQ:-jq}
git_bin=${GIT:-git}
rustc_bin=${RUSTC:-rustc}

if ! command -v "$jq_bin" >/dev/null 2>&1; then
  printf 'error: %s is required to run %s\n' "$jq_bin" "$0" >&2
  exit 2
fi
if ! command -v "$git_bin" >/dev/null 2>&1; then
  printf 'error: %s is required to run %s\n' "$git_bin" "$0" >&2
  exit 2
fi

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P) || exit 1
temporary=$(mktemp -d "${TMPDIR:-/tmp}/frost-phase-receipt.XXXXXX") || exit 1
readonly temporary
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Shared jq predicate validating frost-receipt/v1 schema, non-empty gates, and path alignment.
validate_receipt_json() {
  local receipt_file=$1 expected_change=$2 expected_phase=$3 expected_sha7=$4
  # shellcheck disable=SC2016 # $exp_change, $exp_phase, $exp_sha7 are jq variables.
  "$jq_bin" -e \
    --arg exp_change "$expected_change" \
    --arg exp_phase "$expected_phase" \
    --arg exp_sha7 "$expected_sha7" \
    '
    (type == "object")
    and (.schema == "frost-receipt/v1")
    and (.change | type == "string" and test("^[a-z0-9][a-z0-9._-]*$") and . == $exp_change)
    and (.phase | type == "string" and test("^E[0-9]+$") and . == $exp_phase)
    and (.round | type == "string" and test("^R[0-9]+([A-Za-z0-9._-]*)?$"))
    and (.tested_commit | type == "string" and test("^[0-9a-f]{40}$") and (.[0:7] == $exp_sha7))
    and (.captured_at | type == "string" and test("^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"))
    and (.host | type == "string" and length > 0)
    and (.rustc | type == "string" and length > 0)
    and (.gates | type == "array" and length > 0 and all(.[];
      type == "object"
      and (.target | type == "string" and length > 0)
      and (.exit | type == "number" and floor == .)
      and ((has("tested_commit") | not)
           or (.tested_commit | type == "string" and test("^[0-9a-f]{7,40}$")))
    ))
    and (.pending_ci | type == "array" and all(.[];
      type == "string" and length > 0
    ))
    ' "$receipt_file" >/dev/null 2>&1
}

# Shared commit-existence and ancestry validator used by both write (before
# publishing the append-only slot) and check:
#   1. Top-level tested_commit exists and is an ancestor of HEAD.
#   2. Every per-gate tested_commit exists and is an ancestor of top-level tested_commit.
validate_receipt_commits() {
  local root=$1 receipt_file=$2 display_rel=$3
  local commit_errors=0 tested_commit gate_sha resolved_gate_sha

  if ! "$git_bin" -C "$root" rev-parse --verify HEAD >/dev/null 2>&1; then
    printf 'error: %s is not a git repository with a valid HEAD\n' "$root" >&2
    return 1
  fi

  tested_commit=$("$jq_bin" -r '.tested_commit' "$receipt_file") || return 1
  tested_commit=${tested_commit%$'\r'}
  if ! "$git_bin" -C "$root" cat-file -e "${tested_commit}^{commit}" 2>/dev/null; then
    printf '%s: tested_commit %s does not exist in git history\n' "$display_rel" "$tested_commit" >&2
    return 1
  fi
  if ! "$git_bin" -C "$root" merge-base --is-ancestor "$tested_commit" HEAD 2>/dev/null; then
    printf '%s: tested_commit %s is not an ancestor of HEAD\n' "$display_rel" "$tested_commit" >&2
    return 1
  fi

  "$jq_bin" -r '.gates[] | select(has("tested_commit")) | .tested_commit' "$receipt_file" \
    >"$temporary/gate-commits" || return 1
  while IFS= read -r gate_sha || [[ -n $gate_sha ]]; do
    gate_sha=${gate_sha%$'\r'}
    [[ -z $gate_sha ]] && continue
    if ! resolved_gate_sha=$("$git_bin" -C "$root" rev-parse --verify "${gate_sha}^{commit}" 2>/dev/null); then
      printf '%s: gate tested_commit %s does not exist in git history\n' "$display_rel" "$gate_sha" >&2
      commit_errors=$((commit_errors + 1))
      continue
    fi
    resolved_gate_sha=${resolved_gate_sha%$'\r'}
    if ! "$git_bin" -C "$root" merge-base --is-ancestor "$resolved_gate_sha" "$tested_commit" 2>/dev/null; then
      printf '%s: gate tested_commit %s is not an ancestor of tested_commit %s\n' \
        "$display_rel" "$gate_sha" "$tested_commit" >&2
      commit_errors=$((commit_errors + 1))
    fi
  done <"$temporary/gate-commits"

  if ((commit_errors > 0)); then
    return 1
  fi
  return 0
}

cmd_write() {
  local root_arg="$script_dir/.."
  local phase=${PHASE:-}
  local round=${ROUND:-}
  local change=${CHANGE:-unify-profiles-domains-intervals}
  local commit_ref=${COMMIT:-HEAD}
  local host_val=${HOST:-}
  local rustc_val=${RUSTC_VERSION:-}
  local captured_at=${CAPTURED_AT:-}
  local gate_args=()
  local pending_args=()

  while (($# > 0)); do
    case $1 in
      --root)
        if (($# < 2)); then
          printf 'error: --root requires a value\n' >&2
          exit 2
        fi
        root_arg=$2
        shift 2
        ;;
      --phase)
        if (($# < 2)); then
          printf 'error: --phase requires a value\n' >&2
          exit 2
        fi
        phase=$2
        shift 2
        ;;
      --round)
        if (($# < 2)); then
          printf 'error: --round requires a value\n' >&2
          exit 2
        fi
        round=$2
        shift 2
        ;;
      --change)
        if (($# < 2)); then
          printf 'error: --change requires a value\n' >&2
          exit 2
        fi
        change=$2
        shift 2
        ;;
      --commit)
        if (($# < 2)); then
          printf 'error: --commit requires a value\n' >&2
          exit 2
        fi
        commit_ref=$2
        shift 2
        ;;
      --host)
        if (($# < 2)); then
          printf 'error: --host requires a value\n' >&2
          exit 2
        fi
        host_val=$2
        shift 2
        ;;
      --rustc)
        if (($# < 2)); then
          printf 'error: --rustc requires a value\n' >&2
          exit 2
        fi
        rustc_val=$2
        shift 2
        ;;
      --captured-at)
        if (($# < 2)); then
          printf 'error: --captured-at requires a value\n' >&2
          exit 2
        fi
        captured_at=$2
        shift 2
        ;;
      --gate)
        if (($# < 2)); then
          printf 'error: --gate requires a value\n' >&2
          exit 2
        fi
        gate_args+=("$2")
        shift 2
        ;;
      --pending-ci)
        if (($# < 2)); then
          printf 'error: --pending-ci requires a value\n' >&2
          exit 2
        fi
        pending_args+=("$2")
        shift 2
        ;;
      *)
        printf 'error: unknown option: %s\n' "$1" >&2
        usage
        exit 2
        ;;
    esac
  done

  if [[ -z $phase || -z $round ]]; then
    printf 'error: PHASE and ROUND are required (e.g., PHASE=E2 ROUND=R1)\n' >&2
    exit 2
  fi
  if [[ ! $phase =~ ^E[0-9]+$ ]]; then
    printf 'error: invalid PHASE "%s" (expected E<n>)\n' "$phase" >&2
    exit 2
  fi
  if [[ ! $round =~ ^R[0-9]+([A-Za-z0-9._-]*)?$ ]]; then
    printf 'error: invalid ROUND "%s" (expected R<n>[...])\n' "$round" >&2
    exit 2
  fi
  if [[ ! $change =~ ^[a-z0-9][a-z0-9._-]*$ || $change == *..* ]]; then
    printf 'error: invalid CHANGE "%s"\n' "$change" >&2
    exit 2
  fi

  local root
  root=$(cd -- "$root_arg" && pwd -P) || exit 1
  local change_dir="$root/openspec/changes/$change"
  if [[ ! -d $change_dir ]]; then
    printf 'error: change directory not found: openspec/changes/%s\n' "$change" >&2
    exit 1
  fi

  # Build and validate non-empty gates array BEFORE touching receipt paths so an
  # empty invocation never reserves an append-only (phase, sha7) slot.
  local gates_file="$temporary/gates.json"
  if ((${#gate_args[@]} > 0)); then
    : >"$temporary/gates.jsonl"
    local g rest target_part exit_part summary_part
    for g in "${gate_args[@]}"; do
      if [[ $g != *=* ]]; then
        printf 'error: invalid --gate "%s" (expected TARGET=EXIT[|SUMMARY])\n' "$g" >&2
        exit 2
      fi
      target_part=${g%%=*}
      rest=${g#*=}
      if [[ $rest == *'|'* ]]; then
        exit_part=${rest%%|*}
        summary_part=${rest#*|}
      else
        exit_part=$rest
        summary_part=
      fi
      if [[ -z $target_part || ! $exit_part =~ ^-?[0-9]+$ ]]; then
        printf 'error: invalid --gate "%s" (expected TARGET=EXIT[|SUMMARY])\n' "$g" >&2
        exit 2
      fi
      if [[ -n $summary_part ]]; then
        # shellcheck disable=SC2016 # $target, $exit_code, $summary are jq variables.
        "$jq_bin" -n \
          --arg target "$target_part" \
          --argjson exit_code "$exit_part" \
          --arg summary "$summary_part" \
          '{target: $target, exit: $exit_code, summary: $summary}' >>"$temporary/gates.jsonl"
      else
        # shellcheck disable=SC2016 # $target and $exit_code are jq variables.
        "$jq_bin" -n \
          --arg target "$target_part" \
          --argjson exit_code "$exit_part" \
          '{target: $target, exit: $exit_code}' >>"$temporary/gates.jsonl"
      fi
    done
    "$jq_bin" -s '.' "$temporary/gates.jsonl" >"$gates_file"
  elif [[ -n ${RECEIPT_GATES_JSON:-} ]]; then
    printf '%s\n' "$RECEIPT_GATES_JSON" >"$gates_file"
    if ! "$jq_bin" -e '
      type == "array" and length > 0 and all(.[];
        type == "object"
        and (.target | type == "string" and length > 0)
        and (.exit | type == "number" and floor == .)
        and ((has("tested_commit") | not)
             or (.tested_commit | type == "string" and test("^[0-9a-f]{7,40}$")))
      )
    ' "$gates_file" >/dev/null 2>&1; then
      printf 'error: RECEIPT_GATES_JSON must be a non-empty JSON array of {target, exit} objects\n' >&2
      exit 2
    fi
  else
    printf 'error: at least one gate is required (pass --gate TARGET=EXIT[|SUMMARY] or RECEIPT_GATES_JSON)\n' >&2
    exit 2
  fi

  local tested_commit
  if ! tested_commit=$("$git_bin" -C "$root" rev-parse --verify "${commit_ref}^{commit}" 2>/dev/null); then
    printf 'error: cannot resolve commit "%s"\n' "$commit_ref" >&2
    exit 1
  fi
  tested_commit=${tested_commit%$'\r'}
  if [[ ! $tested_commit =~ ^[0-9a-f]{40}$ ]]; then
    printf 'error: resolved commit is not a 40-hex SHA: %s\n' "$tested_commit" >&2
    exit 1
  fi
  local sha7=${tested_commit:0:7}

  local out_dir="$change_dir/evidence/receipts/$phase"
  local out_rel="openspec/changes/$change/evidence/receipts/$phase/$sha7.json"
  local out_file="$out_dir/$sha7.json"
  if [[ -e $out_file ]]; then
    printf 'error: receipt already exists (append-only): %s\n' "$out_rel" >&2
    exit 1
  fi

  if [[ -z $host_val || -z $rustc_val ]]; then
    local rustc_info=
    if command -v "$rustc_bin" >/dev/null 2>&1; then
      if rustc_info=$("$rustc_bin" -vV 2>/dev/null); then
        if [[ -z $host_val ]]; then
          host_val=$(printf '%s\n' "$rustc_info" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | head -n 1)
          host_val=${host_val%$'\r'}
        fi
        if [[ -z $rustc_val ]]; then
          rustc_val=$(printf '%s\n' "$rustc_info" | "$jq_bin" -rR 'select(startswith("release: ")) | sub("^release: "; "")' | head -n 1)
          rustc_val=${rustc_val%$'\r'}
        fi
      fi
    fi
  fi
  if [[ -z $host_val ]]; then
    local arch os
    arch=$(uname -m 2>/dev/null || printf 'unknown')
    os=$(uname -s 2>/dev/null || printf 'unknown')
    host_val="${arch}-${os}"
  fi
  if [[ -z $rustc_val ]]; then
    rustc_val=unknown
  fi
  if [[ -z $captured_at ]]; then
    captured_at=$(TZ=UTC date -u '+%Y-%m-%dT%H:%M:%SZ') || exit 1
  fi
  if [[ ! $captured_at =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$ ]]; then
    printf 'error: invalid captured_at timestamp "%s" (expected YYYY-MM-DDTHH:MM:SSZ)\n' "$captured_at" >&2
    exit 2
  fi

  # Build pending_ci array JSON.
  local pending_file="$temporary/pending.json"
  if ((${#pending_args[@]} > 0)); then
    printf '%s\n' "${pending_args[@]}" | "$jq_bin" -R -s 'split("\n") | map(select(length > 0))' >"$pending_file"
  elif [[ -n ${RECEIPT_PENDING_CI_JSON:-} ]]; then
    printf '%s\n' "$RECEIPT_PENDING_CI_JSON" >"$pending_file"
    if ! "$jq_bin" -e 'type == "array" and all(.[]; type == "string" and length > 0)' "$pending_file" >/dev/null 2>&1; then
      printf 'error: RECEIPT_PENDING_CI_JSON must be a JSON array of non-empty strings\n' >&2
      exit 2
    fi
  elif [[ -n ${PENDING_CI:-} ]]; then
    printf '%s' "$PENDING_CI" | "$jq_bin" -R -s 'split(",") | map(gsub("^\\s+|\\s+$"; "")) | map(select(length > 0))' >"$pending_file"
  else
    printf '[]\n' >"$pending_file"
  fi

  local staged="$temporary/receipt.json"
  # shellcheck disable=SC2016 # $gates and $pending are jq slurpfile variables.
  "$jq_bin" -n \
    --arg schema "frost-receipt/v1" \
    --arg change "$change" \
    --arg phase "$phase" \
    --arg round "$round" \
    --arg tested_commit "$tested_commit" \
    --arg captured_at "$captured_at" \
    --arg host "$host_val" \
    --arg rustc "$rustc_val" \
    --slurpfile gates "$gates_file" \
    --slurpfile pending "$pending_file" \
    '{
      schema: $schema,
      change: $change,
      phase: $phase,
      round: $round,
      tested_commit: $tested_commit,
      captured_at: $captured_at,
      host: $host,
      rustc: $rustc,
      gates: $gates[0],
      pending_ci: $pending[0]
    }' >"$staged"

  if ! validate_receipt_json "$staged" "$change" "$phase" "$sha7"; then
    printf 'error: generated receipt failed schema validation\n' >&2
    exit 1
  fi

  # Validate commit existence and ancestry BEFORE creating directories or locking
  # the append-only (phase, sha7) slot so bad SHAs never poison the slot.
  if ! validate_receipt_commits "$root" "$staged" "$out_rel"; then
    exit 1
  fi

  mkdir -p "$out_dir"
  local dest_tmp
  dest_tmp=$(mktemp "$out_dir/.receipt.tmp.XXXXXX") || exit 1
  if cp "$staged" "$dest_tmp" && ln "$dest_tmp" "$out_file" 2>/dev/null; then
    rm -f -- "$dest_tmp"
  else
    rm -f -- "$dest_tmp"
    if [[ -e $out_file ]]; then
      printf 'error: receipt already exists (append-only): %s\n' "$out_rel" >&2
    fi
    exit 1
  fi

  printf '%s\n' "$out_rel"
}

# Return 0 if any path component of $2 under $1 is a symlink.
has_symlink_component() {
  local cur=$1 rest=$2 segment
  while [[ -n $rest ]]; do
    if [[ $rest == */* ]]; then
      segment=${rest%%/*}
      rest=${rest#*/}
    else
      segment=$rest
      rest=
    fi
    [[ -z $segment ]] && continue
    cur="$cur/$segment"
    if [[ -L $cur ]]; then
      return 0
    fi
  done
  return 1
}

cmd_check() {
  local base_ref=${FROST_RECEIPT_BASE_REF:-}
  local root_arg=''
  local seen_root=0

  while (($# > 0)); do
    case $1 in
      --base-ref)
        if (($# < 2)) || [[ -z $2 ]]; then
          printf 'error: --base-ref requires a non-empty value\n' >&2
          exit 2
        fi
        base_ref=$2
        shift 2
        ;;
      --base-ref=*)
        base_ref=${1#--base-ref=}
        if [[ -z $base_ref ]]; then
          printf 'error: --base-ref requires a non-empty value\n' >&2
          exit 2
        fi
        shift
        ;;
      --)
        shift
        break
        ;;
      -*)
        usage
        exit 2
        ;;
      *)
        if ((seen_root == 1)); then
          usage
          exit 2
        fi
        root_arg=$1
        seen_root=1
        shift
        ;;
    esac
  done

  if (($# > 0)); then
    if ((seen_root == 1 || $# > 1)); then
      usage
      exit 2
    fi
    root_arg=$1
    seen_root=1
  fi

  local root
  root=$(cd -- "${root_arg:-$script_dir/..}" && pwd -P) || exit 1

  if ! "$git_bin" -C "$root" rev-parse --verify HEAD >/dev/null 2>&1; then
    printf 'error: %s is not a git repository with a valid HEAD\n' "$root" >&2
    exit 1
  fi

  local errors=0

  # Enforce append-only receipt history against base_ref when provided via
  # --base-ref or FROST_RECEIPT_BASE_REF.
  if [[ -n $base_ref ]]; then
    local resolved_base base_commit base_commit_short
    if ! resolved_base=$("$git_bin" -C "$root" rev-parse --verify "${base_ref}^{commit}" 2>/dev/null); then
      printf 'error: cannot resolve base ref "%s"\n' "$base_ref" >&2
      exit 1
    fi
    resolved_base=${resolved_base%$'\r'}
    if base_commit=$("$git_bin" -C "$root" merge-base "$resolved_base" HEAD 2>/dev/null); then
      base_commit=${base_commit%$'\r'}
    else
      base_commit=$resolved_base
    fi
    base_commit_short=${base_commit:0:7}

    : >"$temporary/base-tree"
    if ! "$git_bin" -C "$root" ls-tree -r -z --full-tree "$base_commit" -- openspec/changes \
      >"$temporary/base-tree"; then
      printf 'error: failed to inspect receipt tree at base commit %s\n' "$base_commit_short" >&2
      exit 1
    fi

    local entry meta base_rel base_mode base_type base_obj base_rest base_change target_abs
    while IFS= read -r -d '' entry; do
      meta=${entry%%$'\t'*}
      base_rel=${entry#*$'\t'}
      read -r base_mode base_type base_obj <<<"$meta"

      if [[ $base_rel != openspec/changes/* ]]; then
        continue
      fi
      base_rest=${base_rel#openspec/changes/}
      base_change=${base_rest%%/*}
      if [[ -z $base_change || $base_rel != "openspec/changes/${base_change}/evidence/receipts/"* ]]; then
        continue
      fi

      target_abs="$root/$base_rel"
      if [[ $base_type != blob || ($base_mode != 100644 && $base_mode != 100755) ]]; then
        printf '%s: base commit %s contains non-regular receipt entry (mode %s, type %s)\n' \
          "$base_rel" "$base_commit_short" "$base_mode" "$base_type" >&2
        errors=$((errors + 1))
        continue
      fi
      if has_symlink_component "$root" "$base_rel"; then
        printf '%s: published receipt replaced by symlink since %s (append-only violation)\n' \
          "$base_rel" "$base_commit_short" >&2
        errors=$((errors + 1))
        continue
      fi
      if [[ ! -e $target_abs ]]; then
        printf '%s: published receipt deleted since %s (append-only violation)\n' \
          "$base_rel" "$base_commit_short" >&2
        errors=$((errors + 1))
        continue
      fi
      if [[ ! -f $target_abs ]]; then
        printf '%s: published receipt is not a regular file since %s (append-only violation)\n' \
          "$base_rel" "$base_commit_short" >&2
        errors=$((errors + 1))
        continue
      fi
      if ! "$git_bin" -C "$root" cat-file blob "$base_obj" >"$temporary/base-blob" 2>/dev/null; then
        printf '%s: failed to read published receipt blob %s from %s\n' \
          "$base_rel" "$base_obj" "$base_commit_short" >&2
        errors=$((errors + 1))
        continue
      fi
      if ! cmp -s "$temporary/base-blob" "$target_abs"; then
        printf '%s: published receipt content modified since %s (append-only violation)\n' \
          "$base_rel" "$base_commit_short" >&2
        errors=$((errors + 1))
      fi
    done <"$temporary/base-tree"
  fi

  # Discover every JSON file (or symlink) recursively under any evidence/receipts/
  # tree so misplaced, over-nested, or symlinked receipts fail loudly.
  : >"$temporary/receipt-files"
  if [[ -d "$root/openspec/changes" ]]; then
    find "$root/openspec/changes" -path '*/evidence/receipts/*.json' \( -type f -o -type l \) -print0 >"$temporary/receipt-files"
  fi

  local checked=0
  local file rel rest dir_change after_receipts dir_phase file_name file_stem canonical_rel

  while IFS= read -r -d '' file; do
    checked=$((checked + 1))
    rel=${file#"$root"/}
    if [[ -L $file ]]; then
      printf '%s: receipt must be a regular file, not a symlink\n' "$rel" >&2
      errors=$((errors + 1))
      continue
    fi
    rest=${rel#openspec/changes/}
    dir_change=${rest%%/*}
    after_receipts=${rest#*/evidence/receipts/}

    if [[ $after_receipts != */* ]]; then
      printf '%s: misplaced receipt (expected openspec/changes/<change>/evidence/receipts/<phase>/<sha7>.json)\n' "$rel" >&2
      errors=$((errors + 1))
      continue
    fi
    dir_phase=${after_receipts%%/*}
    file_name=${after_receipts#*/}
    file_stem=${file_name%.json}

    if [[ $file_name == */* || -z $dir_change || -z $dir_phase || -z $file_stem ]]; then
      printf '%s: unexpected receipt path structure\n' "$rel" >&2
      errors=$((errors + 1))
      continue
    fi
    canonical_rel="openspec/changes/$dir_change/evidence/receipts/$dir_phase/$file_stem.json"
    if [[ $rel != "$canonical_rel" ]]; then
      printf '%s: misplaced receipt (expected openspec/changes/<change>/evidence/receipts/<phase>/<sha7>.json)\n' "$rel" >&2
      errors=$((errors + 1))
      continue
    fi
    if [[ ! $dir_phase =~ ^E[0-9]+$ ]]; then
      printf '%s: invalid phase directory "%s" (expected E<n>)\n' "$rel" "$dir_phase" >&2
      errors=$((errors + 1))
      continue
    fi
    if [[ ! $file_stem =~ ^[0-9a-f]{7}$ ]]; then
      printf '%s: invalid receipt filename "%s" (expected <sha7>.json)\n' "$rel" "$file_name" >&2
      errors=$((errors + 1))
      continue
    fi

    if ! "$jq_bin" -e . "$file" >/dev/null 2>&1; then
      printf '%s: invalid JSON\n' "$rel" >&2
      errors=$((errors + 1))
      continue
    fi

    if ! validate_receipt_json "$file" "$dir_change" "$dir_phase" "$file_stem"; then
      printf '%s: invalid frost-receipt/v1 schema or path mismatch (expected change=%s phase=%s sha7=%s)\n' \
        "$rel" "$dir_change" "$dir_phase" "$file_stem" >&2
      errors=$((errors + 1))
      continue
    fi

    if ! validate_receipt_commits "$root" "$file" "$rel"; then
      errors=$((errors + 1))
    fi
  done <"$temporary/receipt-files"

  if ((errors > 0)); then
    exit 1
  fi
  if ((checked == 1)); then
    printf 'Verified 1 frost-receipt/v1 receipt.\n'
  else
    printf 'Verified %s frost-receipt/v1 receipts.\n' "$checked"
  fi
}

case $subcommand in
  write) cmd_write "$@" ;;
  check) cmd_check "$@" ;;
  *)
    printf 'error: unknown subcommand "%s" (expected write or check)\n' "$subcommand" >&2
    usage
    exit 2
    ;;
esac
