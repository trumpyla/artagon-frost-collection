#!/usr/bin/env bash
# Run from the root Makefile. `build` uses kache's shared host store so git
# worktrees reuse cached artifacts; `bench` uses fresh isolated stores and
# Cargo outputs per sample.
set -euo pipefail
umask 077

cd "$(dirname "$0")/.."
root=$(pwd -P)
cargo_bin=${CARGO:-cargo}
workload=${FROST_BUILD_WORKLOAD:-facade}
build=("$cargo_bin" build --locked)
case $workload in
  facade)
    build+=(--lib -p frost-collections --features int-set)
    lockfile=Cargo.lock
    ;;
  catalog)
    build+=(--manifest-path verification/catalog/Cargo.toml)
    lockfile=verification/catalog/Cargo.lock
    ;;
  *)
    echo 'FROST_BUILD_WORKLOAD must be facade or catalog.' >&2
    exit 2
    ;;
esac
kache_bin=$(command -v "${KACHE:-kache}") || {
  echo "Install kache to run this optional target (brew install artagon/aitools/kache)." >&2
  exit 1
}

case ${1:-} in
  build)
    # Reuse kache's shared host store across git worktrees instead of creating a
    # per-worktree .frost-kache store. Stay local-only by default unless the
    # caller explicitly overrides KACHE_LOCAL_ONLY.
    unset KACHE_DISABLED
    export RUSTC_WRAPPER="$kache_bin"
    export KACHE_LOCAL_ONLY="${KACHE_LOCAL_ONLY:-1}"
    if [[ $workload == catalog && -z ${CARGO_TARGET_DIR:-} ]]; then
      build+=(--target-dir "${CATALOG_TARGET_DIR:-$root/target/catalog}")
    fi
    exec "${build[@]}"
    ;;
  bench) ;;
  *)
    echo "Usage: $0 build|bench" >&2
    exit 2
    ;;
esac

# Benchmark mode isolates its store and config completely so host cache state,
# target seeding, and any configured remote never affect plain/cold/warm timings.
for var in "${!KACHE_@}"; do
  unset "$var"
done
export KACHE_CONFIG="$root/.config/kache.toml" KACHE_HOST_CONFIG='' KACHE_LOCAL_ONLY=1
export CARGO_INCREMENTAL=0 RUSTC_WORKSPACE_WRAPPER='' CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER=''

use_store() {
  export KACHE_CACHE_DIR="$1/store" KACHE_RUNTIME_DIR="$1/state"
  export KACHE_LOG_FILE_PATH="$1/kache.log"
  mkdir -p "$KACHE_RUNTIME_DIR" "$KACHE_CACHE_DIR"
}

rounds=${FROST_BUILD_BENCH_ROUNDS:-2}
[[ $rounds =~ ^[1-9][0-9]*$ ]] || {
  echo "FROST_BUILD_BENCH_ROUNDS must be a positive integer." >&2
  exit 2
}
command -v hyperfine >/dev/null
command -v jq >/dev/null
build+=(--offline)
bench_root="$root/target/kache-bench"
mkdir -p "$bench_root"
guard="$bench_root/active"
if ! mkdir "$guard"; then
  echo "Cannot acquire the benchmark guard at $guard. Check for another active run." >&2
  echo 'After an unclean exit, confirm the recorded process has stopped before removing the guard.' >&2
  exit 1
fi
# Only this process has acquired the directory. Restrict cleanup to its own
# marker and the empty directory, including when interrupted.
release_guard() {
  if [[ -f $guard/pid-$$ ]]; then
    rm -f -- "$guard/pid-$$"
    rmdir -- "$guard"
  fi
}
trap release_guard EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
: >"$guard/pid-$$"
report=$(mktemp -d "$bench_root/run.XXXXXXXX")
printf 'Build benchmark evidence: %s\n' "$report"
printf -v command_line '%q ' "${build[@]}"
{
  printf 'Command: %s\n' "$command_line"
  printf 'UTC start: '
  date -u '+%Y-%m-%dT%H:%M:%SZ'
  printf 'Revision: '
  git rev-parse HEAD
  printf 'Worktree changes:\n'
  git status --short
  printf 'Lockfile (Git blob): '
  git hash-object "$lockfile"
  printf 'Profile: dev; CARGO_INCREMENTAL=0; fresh target and build dirs; affinity=uncontrolled\n'
  printf 'RUSTFLAGS=%s\nCARGO_ENCODED_RUSTFLAGS=%s\nCARGO_BUILD_TARGET=%s\nCARGO_BUILD_JOBS=%s\n' \
    "${RUSTFLAGS:-}" "${CARGO_ENCODED_RUSTFLAGS:-}" "${CARGO_BUILD_TARGET:-}" "${CARGO_BUILD_JOBS:-}"
  uname -srm
  case $(uname -s) in
    Darwin) sysctl -n machdep.cpu.brand_string 2>/dev/null || echo 'CPU model unavailable' ;;
    Linux) awk -F: '/^model name|^Hardware/{print $2; exit}' /proc/cpuinfo ;;
  esac
  "${RUSTC:-rustc}" -vV
  "$cargo_bin" -V
  "$kache_bin" --version
  hyperfine --version
} >"$report/environment.txt"

# Each round owns an empty store. Keep the cold fill and warm restore adjacent
# and alternate the plain build before/after the pair to expose order effects.
sample() {
  local arm=$1 stem="$report/round-$round-$1" before=0
  local events="$KACHE_RUNTIME_DIR/events.jsonl"
  CARGO_TARGET_DIR=$(mktemp -d "$report/cargo.XXXXXXXX")
  export CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR="$CARGO_TARGET_DIR"
  if [[ $arm == plain ]]; then
    export RUSTC_WRAPPER='' KACHE_DISABLED=1
  else
    export RUSTC_WRAPPER="$kache_bin"
    unset KACHE_DISABLED
    if [[ -f $events ]]; then before=$(wc -l <"$events"); fi
  fi
  printf 'Round %s/%s: %s\n' "$round" "$rounds" "$arm"
  hyperfine --shell bash --runs 1 --show-output --export-json "$stem.json" "$command_line" >"$stem.log" 2>&1 || {
    cat "$stem.log" >&2
    return 1
  }
  if [[ $arm != plain ]]; then
    # Snapshot only this invocation's events. A zero-hit warm build cannot
    # establish cache reuse, even when the command completes successfully.
    [[ -s $events ]] || {
      echo "No kache compiler events for $arm; inspect $stem.log" >&2
      return 1
    }
    tail -n "+$((before + 1))" "$events" >"$stem.events.jsonl"
    jq -s 'group_by(.result) | map({key: .[0].result, value: length}) | from_entries' \
      "$stem.events.jsonl" >"$stem.stats.json"
    if [[ $arm == cold ]]; then
      jq -e '.miss > 0' "$stem.stats.json" >/dev/null || {
        echo "Cold build recorded zero cache misses. See $stem.stats.json" >&2
        return 1
      }
    else
      jq -e '.local_hit > 0' "$stem.stats.json" >/dev/null || {
        echo "Warm build recorded zero local hits. See $stem.stats.json" >&2
        return 1
      }
    fi
  fi
  # Only this mktemp-generated target is removed. All timings and logs survive.
  rm -rf -- "$CARGO_TARGET_DIR"
}

for ((round = 1; round <= rounds; round++)); do
  use_store "$report/round-$round"
  if ((round % 2 == 1)); then sample plain; fi
  sample cold
  sample warm
  if ((round % 2 == 0)); then sample plain; fi
done
