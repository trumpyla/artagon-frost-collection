#!/usr/bin/env bash
# Atomic mkdir quiet-host benchmark lock shared across worktrees on the same host.
# Compatible with Bash 3.2+ and 5.x (no flock dependency, no associative arrays).
set -euo pipefail
export LC_ALL=C

usage() {
  printf 'usage: %s [--lock-dir PATH] [--timeout SECS] [--stale-seconds SECS] -- <command> [args...]\n' "$0" >&2
  exit 2
}

is_uint() {
  [[ $1 =~ ^[0-9]+$ ]]
}

lock_dir=${FROST_BENCH_LOCK_DIR:-${TMPDIR:-/tmp}/frost-bench-quiet-host.lock}
timeout_secs=${FROST_BENCH_LOCK_TIMEOUT:-3600}
stale_secs=${FROST_BENCH_LOCK_STALE_SECS:-14400}

while (($# > 0)); do
  case $1 in
    --lock-dir)
      (($# >= 2)) || usage
      lock_dir=$2
      shift 2
      ;;
    --timeout)
      (($# >= 2)) || usage
      timeout_secs=$2
      shift 2
      ;;
    --stale-seconds)
      (($# >= 2)) || usage
      stale_secs=$2
      shift 2
      ;;
    --)
      shift
      break
      ;;
    -h | --help)
      usage
      ;;
    *)
      printf 'error: unknown option before --: %s\n' "$1" >&2
      usage
      ;;
  esac
done

if (($# == 0)); then
  usage
fi

if [[ -z $lock_dir || $lock_dir == / ]]; then
  printf 'error: invalid lock directory: %q\n' "$lock_dir" >&2
  exit 2
fi
if ! is_uint "$timeout_secs"; then
  printf 'error: --timeout must be a non-negative integer: %q\n' "$timeout_secs" >&2
  exit 2
fi
if ! is_uint "$stale_secs"; then
  printf 'error: --stale-seconds must be a non-negative integer: %q\n' "$stale_secs" >&2
  exit 2
fi

lock_parent=$(dirname "$lock_dir")
mkdir -p "$lock_parent"

owns_lock=0
cleanup_lock() {
  if ((owns_lock == 1)); then
    rm -rf "$lock_dir" 2>/dev/null || true
    owns_lock=0
  fi
}
trap cleanup_lock EXIT INT TERM HUP

read_owner_field() {
  local field=$1
  local owner_file="$lock_dir/owner"
  local line=''
  if [[ ! -f $owner_file ]]; then
    return 1
  fi
  while IFS= read -r line || [[ -n $line ]]; do
    case $line in
      "$field"=*)
        printf '%s\n' "${line#*=}"
        return 0
        ;;
    esac
  done <"$owner_file"
  return 1
}

try_reclaim_stale() {
  local holder_pid=''
  local holder_epoch=''
  local now_epoch=0
  local age=0
  local stale_dir=''

  if [[ ! -d $lock_dir ]]; then
    return 1
  fi
  holder_pid=$(read_owner_field pid || true)
  holder_epoch=$(read_owner_field started_epoch || true)
  now_epoch=$(date -u '+%s')

  if [[ -n $holder_pid ]] && is_uint "$holder_pid"; then
    if kill -0 "$holder_pid" 2>/dev/null; then
      return 1
    fi
    # Holder PID is no longer alive on this host; reclaim atomically via rename.
    stale_dir="${lock_dir}.reclaim.$$.${now_epoch}"
    if mv "$lock_dir" "$stale_dir" 2>/dev/null; then
      rm -rf "$stale_dir" 2>/dev/null || true
      printf 'bench-lock: reclaimed stale lock held by dead pid %s\n' "$holder_pid" >&2
      return 0
    fi
    return 1
  fi

  if [[ -n $holder_epoch ]] && is_uint "$holder_epoch"; then
    age=$((now_epoch - holder_epoch))
    if ((stale_secs > 0 && age >= stale_secs)); then
      stale_dir="${lock_dir}.reclaim.$$.${now_epoch}"
      if mv "$lock_dir" "$stale_dir" 2>/dev/null; then
        rm -rf "$stale_dir" 2>/dev/null || true
        printf 'bench-lock: reclaimed aged lock (%ss >= %ss)\n' "$age" "$stale_secs" >&2
        return 0
      fi
    fi
  fi
  return 1
}

start_epoch=$(date -u '+%s')
waited=0
while true; do
  if mkdir "$lock_dir" 2>/dev/null; then
    owns_lock=1
    now_epoch=$(date -u '+%s')
    now_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
    printf 'pid=%s\nstarted_epoch=%s\nstarted_utc=%s\n' "$$" "$now_epoch" "$now_utc" >"$lock_dir/owner"
    if ((waited == 1)); then
      printf 'bench-lock: acquired %s after waiting\n' "$lock_dir" >&2
    fi
    break
  fi

  if try_reclaim_stale; then
    continue
  fi

  now_epoch=$(date -u '+%s')
  elapsed=$((now_epoch - start_epoch))
  if ((elapsed >= timeout_secs)); then
    holder_pid=$(read_owner_field pid || printf 'unknown')
    printf 'error: bench-lock timed out after %ss waiting for %s (holder pid=%s)\n' \
      "$elapsed" "$lock_dir" "$holder_pid" >&2
    exit 3
  fi
  if ((waited == 0)); then
    holder_pid=$(read_owner_field pid || printf 'unknown')
    printf 'bench-lock: waiting on %s (holder pid=%s)\n' "$lock_dir" "$holder_pid" >&2
    waited=1
  fi
  sleep 1
done

cmd_rc=0
if "$@"; then
  cmd_rc=0
else
  cmd_rc=$?
fi

cleanup_lock
trap - EXIT INT TERM HUP
exit "$cmd_rc"
