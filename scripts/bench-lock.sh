#!/usr/bin/env bash
# Atomic mkdir quiet-host benchmark lock shared across worktrees on the same host.
# Compatible with Bash 3.2+ and 5.x (no flock dependency, no associative arrays).
set -euo pipefail
export LC_ALL=C

usage() {
  printf 'usage: %s [--lock-dir PATH] [--timeout SECS] [--stale-seconds SECS] [--init-grace-seconds SECS] -- <command> [args...]\n' "$0" >&2
  exit 2
}

is_uint() {
  [[ $1 =~ ^[0-9]+$ ]]
}

make_token() {
  local rand=''
  if [[ -r /dev/urandom ]] && command -v od >/dev/null 2>&1; then
    rand=$(od -An -N8 -tx1 /dev/urandom 2>/dev/null | tr -d ' \t\n\r' || true)
  fi
  if [[ -z $rand ]]; then
    rand="${RANDOM}-${RANDOM}"
  fi
  printf '%s-%s-%s\n' "$$" "$(date -u '+%s')" "$rand"
}

pid_is_alive() {
  local pid=$1
  local err=''
  if err=$(kill -0 "$pid" 2>&1); then
    return 0
  fi
  case $err in
    *'not permitted'*)
      return 0
      ;;
    *) ;;
  esac
  return 1
}

dir_mtime_epoch() {
  local path=$1
  local os_name=''
  local mtime=''
  os_name=$(uname -s 2>/dev/null || printf 'unknown')
  case $os_name in
    Darwin | *BSD)
      if mtime=$(stat -f '%m' "$path" 2>/dev/null) && is_uint "$mtime"; then
        printf '%s\n' "$mtime"
        return 0
      fi
      if mtime=$(stat -c '%Y' "$path" 2>/dev/null) && is_uint "$mtime"; then
        printf '%s\n' "$mtime"
        return 0
      fi
      ;;
    *)
      if mtime=$(stat -c '%Y' "$path" 2>/dev/null) && is_uint "$mtime"; then
        printf '%s\n' "$mtime"
        return 0
      fi
      if mtime=$(stat -f '%m' "$path" 2>/dev/null) && is_uint "$mtime"; then
        printf '%s\n' "$mtime"
        return 0
      fi
      ;;
  esac
  return 1
}

read_owner_field() {
  local dir=$1
  local field=$2
  local owner_file="$dir/owner"
  local line=''
  if [[ ! -f $owner_file ]]; then
    return 1
  fi
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    case $line in
      "$field"=*)
        printf '%s\n' "${line#*=}"
        return 0
        ;;
      *) ;;
    esac
  done <"$owner_file"
  return 1
}

write_owner_atomic() {
  local dir=$1
  local token=$2
  local epoch=$3
  local utc=$4
  local tmp_file="$dir/.owner.$$.tmp"
  printf 'pid=%s\ntoken=%s\nstarted_epoch=%s\nstarted_utc=%s\n' \
    "$$" "$token" "$epoch" "$utc" >"$tmp_file"
  mv -f "$tmp_file" "$dir/owner"
}

owner_matches_self() {
  local dir=$1
  local expected_token=$2
  local cur_pid=''
  local cur_token=''
  cur_pid=$(read_owner_field "$dir" pid || true)
  cur_token=$(read_owner_field "$dir" token || true)
  [[ $cur_pid == "$$" && $cur_token == "$expected_token" ]]
}

default_lock_dir="/tmp/frost-bench-host-$(id -u).lock.d"
lock_dir=${FROST_BENCH_LOCK_DIR:-${FROST_BENCH_LOCK_PATH:-$default_lock_dir}}
timeout_secs=${FROST_BENCH_LOCK_TIMEOUT:-3600}
stale_secs=${FROST_BENCH_LOCK_STALE_SECS:-14400}
init_grace_secs=${FROST_BENCH_LOCK_INIT_GRACE_SECS:-5}
reclaim_stale_secs=60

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
    --init-grace-seconds)
      (($# >= 2)) || usage
      init_grace_secs=$2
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

# Strip trailing slashes while preserving "/" so root is rejected below.
while [[ $lock_dir == */ && $lock_dir != / ]]; do
  lock_dir=${lock_dir%/}
done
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
if ! is_uint "$init_grace_secs"; then
  printf 'error: --init-grace-seconds must be a non-negative integer: %q\n' "$init_grace_secs" >&2
  exit 2
fi

lock_parent=$(dirname "$lock_dir")
mkdir -p "$lock_parent"
lock_parent_phys=$(cd "$lock_parent" && pwd -P)
lock_base=$(basename "$lock_dir")
if [[ $lock_parent_phys == / ]]; then
  lock_dir_canon="/$lock_base"
else
  lock_dir_canon="$lock_parent_phys/$lock_base"
fi
reclaim_lock="${lock_dir_canon}.reclaim.d"

# Reentrant pass-through when this process tree already holds this host lock.
if [[ -n ${FROST_BENCH_LOCK_HELD:-} ]]; then
  if [[ -z ${FROST_BENCH_LOCK_HELD_DIR:-} || ${FROST_BENCH_LOCK_HELD_DIR} == "$lock_dir_canon" ]]; then
    cmd_rc=0
    if "$@"; then
      cmd_rc=0
    else
      cmd_rc=$?
    fi
    exit "$cmd_rc"
  fi
fi

owns_lock=0
owner_written=0
owner_token=''
owns_reclaim=0
reclaim_owner_written=0
reclaim_token=''
child_pid=''
sleep_pid=''

release_reclaim_lock() {
  if ((owns_reclaim == 1)); then
    if ((reclaim_owner_written == 1)); then
      if owner_matches_self "$reclaim_lock" "$reclaim_token"; then
        rm -rf "$reclaim_lock" 2>/dev/null || true
      fi
    else
      if [[ ! -e $reclaim_lock/owner ]]; then
        rm -f "$reclaim_lock/.owner.$$.tmp" 2>/dev/null || true
        rmdir "$reclaim_lock" 2>/dev/null || true
      fi
    fi
    owns_reclaim=0
    reclaim_owner_written=0
    reclaim_token=''
  fi
}

cleanup_lock() {
  if [[ -n $sleep_pid ]]; then
    kill "$sleep_pid" 2>/dev/null || true
    wait "$sleep_pid" 2>/dev/null || true
    sleep_pid=''
  fi
  release_reclaim_lock
  if ((owns_lock == 1)); then
    if ((owner_written == 1)); then
      if owner_matches_self "$lock_dir_canon" "$owner_token"; then
        rm -rf "$lock_dir_canon" 2>/dev/null || true
      fi
    else
      if [[ ! -e $lock_dir_canon/owner ]]; then
        rm -f "$lock_dir_canon/.owner.$$.tmp" 2>/dev/null || true
        rmdir "$lock_dir_canon" 2>/dev/null || true
      fi
    fi
    owns_lock=0
    owner_written=0
    owner_token=''
  fi
}

# shellcheck disable=SC2329 # Invoked via INT/TERM/HUP signal traps.
on_signal() {
  local sig=$1
  local code=$2
  trap - EXIT INT TERM HUP
  if [[ -n $sleep_pid ]]; then
    kill "$sleep_pid" 2>/dev/null || true
    wait "$sleep_pid" 2>/dev/null || true
    sleep_pid=''
  fi
  if [[ -n $child_pid ]]; then
    if pid_is_alive "$child_pid"; then
      kill "-$sig" "$child_pid" 2>/dev/null || true
    fi
    wait "$child_pid" 2>/dev/null || true
    child_pid=''
  fi
  cleanup_lock
  exit "$code"
}

trap 'cleanup_lock' EXIT
trap 'on_signal INT 130' INT
trap 'on_signal TERM 143' TERM
trap 'on_signal HUP 129' HUP

acquire_lock_now() {
  local now_epoch=''
  local now_utc=''
  if mkdir "$lock_dir_canon" 2>/dev/null; then
    owns_lock=1
    owner_written=0
    owner_token=$(make_token)
    now_epoch=$(date -u '+%s')
    now_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
    write_owner_atomic "$lock_dir_canon" "$owner_token" "$now_epoch" "$now_utc"
    owner_written=1
    return 0
  fi
  return 1
}

try_clear_stale_reclaim_lock() {
  local now_epoch=$1
  local r_pid=''
  local r_token=''
  local r_epoch=''
  local r_mtime=''
  local r_stale=0
  local dead_dir=''
  local post_pid=''
  local post_token=''

  if [[ ! -d $reclaim_lock ]]; then
    return 1
  fi
  r_pid=$(read_owner_field "$reclaim_lock" pid || true)
  r_token=$(read_owner_field "$reclaim_lock" token || true)
  r_epoch=$(read_owner_field "$reclaim_lock" started_epoch || true)

  if [[ -n $r_pid ]] && is_uint "$r_pid"; then
    if pid_is_alive "$r_pid"; then
      return 1
    fi
    r_stale=1
  elif [[ -s $reclaim_lock/owner ]]; then
    if [[ -n $r_epoch ]] && is_uint "$r_epoch" && ((now_epoch - r_epoch >= reclaim_stale_secs)); then
      r_stale=1
    fi
  else
    r_mtime=$(dir_mtime_epoch "$reclaim_lock" || true)
    if [[ -n $r_mtime ]] && is_uint "$r_mtime" && ((now_epoch - r_mtime >= init_grace_secs)); then
      r_stale=1
    fi
  fi

  if ((r_stale == 0)); then
    return 1
  fi

  dead_dir="${reclaim_lock}.dead.$$.${now_epoch}.${RANDOM}"
  if ! mv "$reclaim_lock" "$dead_dir" 2>/dev/null; then
    return 1
  fi
  post_pid=$(read_owner_field "$dead_dir" pid || true)
  post_token=$(read_owner_field "$dead_dir" token || true)
  if [[ -n $post_pid ]] && is_uint "$post_pid" && pid_is_alive "$post_pid"; then
    mv "$dead_dir" "$reclaim_lock" 2>/dev/null || true
    return 1
  fi
  if [[ -n $r_pid && ($post_pid != "$r_pid" || $post_token != "$r_token") ]]; then
    mv "$dead_dir" "$reclaim_lock" 2>/dev/null || true
    return 1
  fi
  rm -rf "$dead_dir" 2>/dev/null || true
  return 0
}

try_reclaim_stale() {
  local holder_pid=''
  local holder_token=''
  local holder_epoch=''
  local now_epoch=0
  local now_utc=''
  local age=0
  local dir_mtime=''
  local stale_reason=''
  local stale_dir=''
  local post_pid=''
  local post_token=''
  local post_epoch=''
  local verified_stale=0

  if [[ ! -d $lock_dir_canon ]]; then
    return 0
  fi

  now_epoch=$(date -u '+%s')
  if ! mkdir "$reclaim_lock" 2>/dev/null; then
    if try_clear_stale_reclaim_lock "$now_epoch"; then
      return 0
    fi
    return 1
  fi
  owns_reclaim=1
  reclaim_owner_written=0
  reclaim_token=$(make_token)
  now_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  write_owner_atomic "$reclaim_lock" "$reclaim_token" "$now_epoch" "$now_utc"
  reclaim_owner_written=1

  if [[ ! -d $lock_dir_canon ]]; then
    release_reclaim_lock
    return 0
  fi

  holder_pid=$(read_owner_field "$lock_dir_canon" pid || true)
  holder_token=$(read_owner_field "$lock_dir_canon" token || true)
  holder_epoch=$(read_owner_field "$lock_dir_canon" started_epoch || true)
  now_epoch=$(date -u '+%s')

  if [[ -n $holder_pid ]] && is_uint "$holder_pid"; then
    if pid_is_alive "$holder_pid"; then
      release_reclaim_lock
      return 1
    fi
    stale_reason='dead_pid'
  elif [[ -s $lock_dir_canon/owner ]]; then
    if [[ -n $holder_epoch ]] && is_uint "$holder_epoch"; then
      age=$((now_epoch - holder_epoch))
      if ((stale_secs > 0 && age >= stale_secs)); then
        stale_reason='aged_owner'
      fi
    fi
    if [[ -z $stale_reason ]]; then
      dir_mtime=$(dir_mtime_epoch "$lock_dir_canon" || true)
      if [[ -n $dir_mtime ]] && is_uint "$dir_mtime" && ((now_epoch - dir_mtime >= init_grace_secs)); then
        stale_reason='corrupt_owner'
      fi
    fi
  else
    dir_mtime=$(dir_mtime_epoch "$lock_dir_canon" || true)
    if [[ -n $dir_mtime ]] && is_uint "$dir_mtime" && ((now_epoch - dir_mtime >= init_grace_secs)); then
      stale_reason='abandoned_init'
    fi
  fi

  if [[ -z $stale_reason ]]; then
    release_reclaim_lock
    return 1
  fi

  stale_dir="${lock_dir_canon}.stale.$$.${now_epoch}.${RANDOM}"
  if ! mv "$lock_dir_canon" "$stale_dir" 2>/dev/null; then
    release_reclaim_lock
    return 1
  fi

  # Re-verify owner identity after atomic move before deleting the directory.
  post_pid=$(read_owner_field "$stale_dir" pid || true)
  post_token=$(read_owner_field "$stale_dir" token || true)
  post_epoch=$(read_owner_field "$stale_dir" started_epoch || true)

  verified_stale=0
  if [[ -n $post_pid ]] && is_uint "$post_pid" && pid_is_alive "$post_pid"; then
    verified_stale=0
  else
    case $stale_reason in
      dead_pid)
        if [[ $post_pid == "$holder_pid" && $post_token == "$holder_token" ]]; then
          verified_stale=1
        fi
        ;;
      aged_owner | corrupt_owner)
        if [[ -z $post_pid && $post_token == "$holder_token" && $post_epoch == "$holder_epoch" ]]; then
          verified_stale=1
        fi
        ;;
      abandoned_init)
        if [[ ! -s $stale_dir/owner ]]; then
          verified_stale=1
        fi
        ;;
      *) ;;
    esac
  fi

  if ((verified_stale == 0)); then
    mv "$stale_dir" "$lock_dir_canon" 2>/dev/null || true
    release_reclaim_lock
    return 1
  fi

  rm -rf "$stale_dir" 2>/dev/null || true
  case $stale_reason in
    dead_pid)
      printf 'bench-lock: reclaimed stale lock held by dead pid %s\n' "$holder_pid" >&2
      ;;
    aged_owner)
      printf 'bench-lock: reclaimed aged lock (%ss >= %ss)\n' "$age" "$stale_secs" >&2
      ;;
    corrupt_owner)
      printf 'bench-lock: reclaimed lock with invalid owner metadata\n' >&2
      ;;
    abandoned_init)
      printf 'bench-lock: reclaimed lock from interrupted initialization\n' >&2
      ;;
    *) ;;
  esac

  # Claim the newly freed lock before releasing the reclaim mutex so concurrent
  # waiters always observe a fully initialized live owner directory.
  acquire_lock_now || true
  release_reclaim_lock
  return 0
}

start_epoch=$(date -u '+%s')
waited=0
while true; do
  if acquire_lock_now; then
    if ((waited == 1)); then
      printf 'bench-lock: acquired %s after waiting\n' "$lock_dir_canon" >&2
    fi
    break
  fi

  if try_reclaim_stale; then
    if ((owns_lock == 1)); then
      if ((waited == 1)); then
        printf 'bench-lock: acquired %s after waiting\n' "$lock_dir_canon" >&2
      fi
      break
    fi
    continue
  fi

  now_epoch=$(date -u '+%s')
  elapsed=$((now_epoch - start_epoch))
  if ((elapsed >= timeout_secs)); then
    holder_pid=$(read_owner_field "$lock_dir_canon" pid || printf 'unknown')
    printf 'error: bench-lock timed out after %ss waiting for %s (holder pid=%s)\n' \
      "$elapsed" "$lock_dir_canon" "$holder_pid" >&2
    exit 3
  fi
  if ((waited == 0)); then
    holder_pid=$(read_owner_field "$lock_dir_canon" pid || printf 'unknown')
    printf 'bench-lock: waiting on %s (holder pid=%s)\n' "$lock_dir_canon" "$holder_pid" >&2
    waited=1
  fi
  sleep 1 &
  sleep_pid=$!
  wait "$sleep_pid" 2>/dev/null || true
  sleep_pid=''
done

cmd_rc=0
if { true <&0; } 2>/dev/null; then
  exec 3<&0
  FROST_BENCH_LOCK_HELD="$owner_token" \
    FROST_BENCH_LOCK_HELD_DIR="$lock_dir_canon" \
    "$@" <&3 3<&- &
  child_pid=$!
  exec 3<&-
else
  FROST_BENCH_LOCK_HELD="$owner_token" \
    FROST_BENCH_LOCK_HELD_DIR="$lock_dir_canon" \
    "$@" &
  child_pid=$!
fi

if wait "$child_pid"; then
  cmd_rc=0
else
  cmd_rc=$?
fi
child_pid=''

cleanup_lock
trap - EXIT INT TERM HUP
exit "$cmd_rc"
