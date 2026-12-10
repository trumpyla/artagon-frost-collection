#!/usr/bin/env bash
# Repeatable 4-combination Make (4.4.1, 3.81) x Bash (5.x, 3.2) portability matrix
# runner for Frost shell tooling, static analysis (ShellCheck + shfmt), and Bats
# verification suites. Records exact tested tool versions and fails closed when
# any pinned Make or Bash version is unavailable.
# Compatible with Bash 3.2+ and 5.x (no mapfile or associative arrays).
set -euo pipefail
export LC_ALL=C

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
cd "$root"

jq_bin=${JQ:-jq}
shellcheck_bin=${SHELLCHECK:-shellcheck}
shfmt_bin=${SHFMT:-shfmt}
bats_bin=${BATS:-bats}
bats_target=${SHELL_PORTABILITY_BATS_TARGET:-verification/shell}
receipt_path=${SHELL_PORTABILITY_RECEIPT:-}

first_line() {
  local out=''
  local line=''
  if ! out=$("$@" 2>&1); then
    return 1
  fi
  IFS= read -r line <<<"$out" || true
  printf '%s\n' "${line%$'\r'}"
}

extract_make_version() {
  local line=$1
  if [[ $line != 'GNU Make '* ]]; then
    return 1
  fi
  local rest=${line#GNU Make }
  printf '%s\n' "${rest%% *}"
}

extract_bash_version() {
  local line=$1
  if [[ $line != 'GNU bash, version '* ]]; then
    return 1
  fi
  local rest=${line#GNU bash, version }
  rest=${rest%%(*}
  printf '%s\n' "${rest%% *}"
}

find_make_exact() {
  local want=$1
  shift
  local cand=''
  local ver=''
  local num=''
  for cand in "$@"; do
    [[ -n $cand ]] || continue
    if ! command -v "$cand" >/dev/null 2>&1; then
      continue
    fi
    if ver=$(first_line "$cand" --version) && num=$(extract_make_version "$ver") && [[ $num == "$want" ]]; then
      command -v "$cand"
      return 0
    fi
  done
  return 1
}

find_bash_exact() {
  local want=$1
  shift
  local cand=''
  local ver=''
  local num=''
  for cand in "$@"; do
    [[ -n $cand ]] || continue
    if ! command -v "$cand" >/dev/null 2>&1; then
      continue
    fi
    if ver=$(first_line "$cand" --version) && num=$(extract_bash_version "$ver") && [[ $num == "$want" ]]; then
      command -v "$cand"
      return 0
    fi
  done
  return 1
}

find_bash_major() {
  local major=$1
  shift
  local cand=''
  local ver=''
  local num=''
  for cand in "$@"; do
    [[ -n $cand ]] || continue
    if ! command -v "$cand" >/dev/null 2>&1; then
      continue
    fi
    if ver=$(first_line "$cand" --version) && num=$(extract_bash_version "$ver") && [[ $num =~ ^${major}\.[0-9]+(\.[0-9]+)?$ ]]; then
      command -v "$cand"
      return 0
    fi
  done
  return 1
}

readonly REQUIRED_MAKE_MODERN='4.4.1'
readonly REQUIRED_MAKE_LEGACY='3.81'
readonly REQUIRED_BASH_LEGACY='3.2.57'

make_modern=${SHELL_PORTABILITY_MAKE_MODERN:-}
if [[ -z $make_modern ]]; then
  make_modern=$(find_make_exact "$REQUIRED_MAKE_MODERN" \
    /opt/homebrew/bin/gmake \
    /usr/local/bin/gmake \
    gmake \
    "$HOME/.local/frost-portability/bin/make-4.4.1" \
    make-4.4.1 \
    /usr/bin/make \
    make || true)
fi
make_legacy=${SHELL_PORTABILITY_MAKE_LEGACY:-}
if [[ -z $make_legacy ]]; then
  make_legacy=$(find_make_exact "$REQUIRED_MAKE_LEGACY" /usr/bin/make make-3.81 "$HOME/.local/frost-portability/bin/make-3.81" || true)
fi

bash_modern=${SHELL_PORTABILITY_BASH_MODERN:-}
if [[ -z $bash_modern ]]; then
  bash_modern=$(find_bash_major 5 /opt/homebrew/bin/bash /usr/local/bin/bash /usr/bin/bash /bin/bash bash || true)
fi
bash_legacy=${SHELL_PORTABILITY_BASH_LEGACY:-}
if [[ -z $bash_legacy ]]; then
  bash_legacy=$(find_bash_exact "$REQUIRED_BASH_LEGACY" /bin/bash bash-3.2 "$HOME/.local/frost-portability/bin/bash-3.2" || true)
fi

if [[ -z $make_modern ]]; then
  printf 'error: shell-portability requires exact GNU Make %s (set SHELL_PORTABILITY_MAKE_MODERN)\n' "$REQUIRED_MAKE_MODERN" >&2
  exit 2
fi
if [[ -z $make_legacy ]]; then
  printf 'error: shell-portability requires exact GNU Make %s (set SHELL_PORTABILITY_MAKE_LEGACY)\n' "$REQUIRED_MAKE_LEGACY" >&2
  exit 2
fi
if [[ -z $bash_modern ]]; then
  printf 'error: shell-portability requires GNU Bash 5.x (set SHELL_PORTABILITY_BASH_MODERN)\n' >&2
  exit 2
fi
if [[ -z $bash_legacy ]]; then
  printf 'error: shell-portability requires exact GNU Bash %s (set SHELL_PORTABILITY_BASH_LEGACY)\n' "$REQUIRED_BASH_LEGACY" >&2
  exit 2
fi

make_modern_ver=$(first_line "$make_modern" --version)
make_legacy_ver=$(first_line "$make_legacy" --version)
bash_modern_ver=$(first_line "$bash_modern" --version)
bash_legacy_ver=$(first_line "$bash_legacy" --version)

make_modern_num=$(extract_make_version "$make_modern_ver" || true)
make_legacy_num=$(extract_make_version "$make_legacy_ver" || true)
bash_modern_num=$(extract_bash_version "$bash_modern_ver" || true)
bash_legacy_num=$(extract_bash_version "$bash_legacy_ver" || true)

if [[ $make_modern_num != "$REQUIRED_MAKE_MODERN" ]]; then
  printf 'error: SHELL_PORTABILITY_MAKE_MODERN (%s) must be exact GNU Make %s (got: %s)\n' \
    "$make_modern" "$REQUIRED_MAKE_MODERN" "$make_modern_ver" >&2
  exit 2
fi
if [[ $make_legacy_num != "$REQUIRED_MAKE_LEGACY" ]]; then
  printf 'error: SHELL_PORTABILITY_MAKE_LEGACY (%s) must be exact GNU Make %s (got: %s)\n' \
    "$make_legacy" "$REQUIRED_MAKE_LEGACY" "$make_legacy_ver" >&2
  exit 2
fi
if [[ ! $bash_modern_num =~ ^5\.[0-9]+(\.[0-9]+)?$ ]]; then
  printf 'error: SHELL_PORTABILITY_BASH_MODERN (%s) must be GNU Bash 5.x (got: %s)\n' "$bash_modern" "$bash_modern_ver" >&2
  exit 2
fi
if [[ $bash_legacy_num != "$REQUIRED_BASH_LEGACY" ]]; then
  printf 'error: SHELL_PORTABILITY_BASH_LEGACY (%s) must be exact GNU Bash %s (got: %s)\n' \
    "$bash_legacy" "$REQUIRED_BASH_LEGACY" "$bash_legacy_ver" >&2
  exit 2
fi

sc_ver=$(first_line "$shellcheck_bin" --version || printf 'unknown')
shfmt_ver=$(first_line "$shfmt_bin" --version || printf 'unknown')
bats_ver=$(first_line "$bats_bin" --version || printf 'unknown')

printf 'shell-portability tool versions:\n'
printf '  make_modern : %s\n' "$make_modern_ver"
printf '  make_legacy : %s\n' "$make_legacy_ver"
printf '  bash_modern : %s\n' "$bash_modern_ver"
printf '  bash_legacy : %s\n' "$bash_legacy_ver"
printf '  shellcheck  : %s\n' "$sc_ver"
printf '  shfmt       : %s\n' "$shfmt_ver"
printf '  bats        : %s\n' "$bats_ver"

# Static analysis gate (ShellCheck + shfmt).
"$make_modern" SHELL="$bash_modern" SHELLCHECK="$shellcheck_bin" SHFMT="$shfmt_bin" shell-lint

run_combo() {
  local label=$1
  local make_exe=$2
  local bash_exe=$3
  printf '=== shell-portability combo: %s ===\n' "$label"
  "$make_exe" SHELL="$bash_exe" SHELL_TEST_BASH="$bash_exe" BATS="$bats_bin" \
    SHELL_TEST_FILES="$bats_target" shell-test
}

run_combo "make-${make_modern_num} x bash-${bash_modern_num}" "$make_modern" "$bash_modern"
run_combo "make-${make_modern_num} x bash-${bash_legacy_num}" "$make_modern" "$bash_legacy"
run_combo "make-${make_legacy_num} x bash-${bash_modern_num}" "$make_legacy" "$bash_modern"
run_combo "make-${make_legacy_num} x bash-${bash_legacy_num}" "$make_legacy" "$bash_legacy"

if [[ -n $receipt_path ]]; then
  mkdir -p "$(dirname "$receipt_path")"
  # shellcheck disable=SC2016
  "$jq_bin" -n \
    --arg schema "frost-shell-portability/v1" \
    --arg make_modern_ver "$make_modern_ver" \
    --arg make_legacy_ver "$make_legacy_ver" \
    --arg bash_modern_ver "$bash_modern_ver" \
    --arg bash_legacy_ver "$bash_legacy_ver" \
    --arg make_modern_num "$make_modern_num" \
    --arg make_legacy_num "$make_legacy_num" \
    --arg bash_modern_num "$bash_modern_num" \
    --arg bash_legacy_num "$bash_legacy_num" \
    --arg shellcheck_ver "$sc_ver" \
    --arg shfmt_ver "$shfmt_ver" \
    --arg bats_ver "$bats_ver" \
    --arg bats_target "$bats_target" \
    '{
      schema: $schema,
      tools: {
        make_modern: $make_modern_ver,
        make_legacy: $make_legacy_ver,
        bash_modern: $bash_modern_ver,
        bash_legacy: $bash_legacy_ver,
        shellcheck: $shellcheck_ver,
        shfmt: $shfmt_ver,
        bats: $bats_ver
      },
      bats_target: $bats_target,
      combinations: [
        {make: $make_modern_num, bash: $bash_modern_num, status: "passed"},
        {make: $make_modern_num, bash: $bash_legacy_num, status: "passed"},
        {make: $make_legacy_num, bash: $bash_modern_num, status: "passed"},
        {make: $make_legacy_num, bash: $bash_legacy_num, status: "passed"}
      ],
      status: "passed"
    }' >"$receipt_path"
  printf 'shell-portability: wrote receipt %s\n' "$receipt_path"
fi

printf 'shell-portability: all 4 Make (%s/%s) x Bash (%s/%s) combinations passed\n' \
  "$make_modern_num" "$make_legacy_num" "$bash_modern_num" "$bash_legacy_num"
