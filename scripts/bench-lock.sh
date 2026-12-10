#!/usr/bin/env bash
# Kernel-atomic fcntl.flock quiet-host benchmark lock shared across worktrees.
# Preserves stdin/stdout/stderr, exact child exit codes, process-group
# INT/TERM/HUP forwarding with escalation and full descendant draining before
# lock release, inherited-flock crash protection, and live-token + kernel-flock
# reentrancy.
# Compatible with Bash 3.2+ and 5.x on macOS and Linux.
set -euo pipefail
export LC_ALL=C

python_bin=${PYTHON:-python3}
if ! command -v "$python_bin" >/dev/null 2>&1; then
  printf 'error: bench-lock requires python3 (PYTHON=%q not found)\n' "$python_bin" >&2
  exit 2
fi

py_supervisor=$(
  cat <<'PY'
from __future__ import annotations

import errno
import fcntl
import os
import secrets
import selectors
import shutil
import signal
import subprocess
import sys
import time


def usage(prog: str) -> None:
    sys.stderr.write(
        f"usage: {prog} [--lock-dir PATH] [--timeout SECS] [--stale-seconds SECS] "
        "[--init-grace-seconds SECS] [--check-held] -- <command> [args...]\n"
    )
    sys.exit(2)


def is_uint(val: str) -> bool:
    return bool(val) and val.isdigit()


def pid_is_alive(pid: int) -> bool:
    if pid <= 0:
        return False
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False


def pgid_is_alive(pgid: int) -> bool:
    if pgid <= 0:
        return False
    try:
        os.killpg(pgid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False


def read_owner(lock_dir: str) -> dict[str, str]:
    owner_file = os.path.join(lock_dir, "owner")
    data: dict[str, str] = {}
    try:
        with open(owner_file, "r", encoding="utf-8", errors="replace") as fh:
            for raw in fh:
                line = raw.rstrip("\r\n")
                if "=" in line:
                    k, v = line.split("=", 1)
                    data[k] = v
    except OSError:
        return {}
    return data


def write_owner_atomic(lock_dir: str, pid: int, token: str, epoch: int, utc: str) -> None:
    tmp_path = os.path.join(lock_dir, f".owner.{pid}.tmp")
    final_path = os.path.join(lock_dir, "owner")
    payload = (
        f"protocol=flock-v1\n"
        f"pid={pid}\n"
        f"token={token}\n"
        f"started_epoch={epoch}\n"
        f"started_utc={utc}\n"
    )
    fd = os.open(tmp_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        os.write(fd, payload.encode("utf-8"))
        os.fsync(fd)
    finally:
        os.close(fd)
    os.replace(tmp_path, final_path)


def flock_is_held_by_other(flock_path: str) -> bool:
    if not os.path.exists(flock_path):
        return False
    fd = -1
    try:
        fd = os.open(flock_path, os.O_RDWR)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
        except OSError as exc:
            if exc.errno in (errno.EACCES, errno.EAGAIN):
                return True
            return False
        else:
            fcntl.flock(fd, fcntl.LOCK_UN)
            return False
    except OSError:
        return False
    finally:
        if fd >= 0:
            try:
                os.close(fd)
            except OSError:
                pass


def is_valid_reentrant(lock_dir_canon: str, flock_path: str) -> bool:
    held_token = os.environ.get("FROST_BENCH_LOCK_HELD", "")
    held_dir = os.environ.get("FROST_BENCH_LOCK_HELD_DIR", "")
    if not held_token or not held_dir:
        return False
    if held_dir != lock_dir_canon:
        return False
    owner = read_owner(lock_dir_canon)
    cur_pid_s = owner.get("pid", "")
    cur_token = owner.get("token", "")
    if not is_uint(cur_pid_s) or cur_token != held_token:
        return False
    if not pid_is_alive(int(cur_pid_s)):
        return False
    return flock_is_held_by_other(flock_path)


def main() -> int:
    if len(sys.argv) < 2:
        usage("bench-lock.sh")
    prog = sys.argv[1]
    args = sys.argv[2:]

    default_lock_dir = f"/tmp/frost-bench-host-{os.getuid()}.lock.d"
    lock_dir = os.environ.get(
        "FROST_BENCH_LOCK_DIR",
        os.environ.get("FROST_BENCH_LOCK_PATH", default_lock_dir),
    )
    timeout_s = os.environ.get("FROST_BENCH_LOCK_TIMEOUT", "3600")
    stale_s = os.environ.get("FROST_BENCH_LOCK_STALE_SECS", "14400")
    init_grace_s = os.environ.get("FROST_BENCH_LOCK_INIT_GRACE_SECS", "5")
    term_grace_s = os.environ.get("FROST_BENCH_LOCK_TERM_GRACE_SECS", "5")
    check_held = False

    cmd: list[str] = []
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--lock-dir":
            if i + 1 >= len(args):
                usage(prog)
            lock_dir = args[i + 1]
            i += 2
        elif arg == "--timeout":
            if i + 1 >= len(args):
                usage(prog)
            timeout_s = args[i + 1]
            i += 2
        elif arg == "--stale-seconds":
            if i + 1 >= len(args):
                usage(prog)
            stale_s = args[i + 1]
            i += 2
        elif arg == "--init-grace-seconds":
            if i + 1 >= len(args):
                usage(prog)
            init_grace_s = args[i + 1]
            i += 2
        elif arg == "--check-held":
            check_held = True
            i += 1
        elif arg == "--":
            cmd = args[i + 1 :]
            break
        elif arg in ("-h", "--help"):
            usage(prog)
        else:
            sys.stderr.write(f"error: unknown option before --: {arg}\n")
            usage(prog)

    while len(lock_dir) > 1 and lock_dir.endswith("/"):
        lock_dir = lock_dir[:-1]
    if not lock_dir or lock_dir == "/":
        sys.stderr.write(f"error: invalid lock directory: {lock_dir!r}\n")
        return 2
    if not is_uint(timeout_s):
        sys.stderr.write(f"error: --timeout must be a non-negative integer: {timeout_s!r}\n")
        return 2
    if not is_uint(stale_s):
        sys.stderr.write(f"error: --stale-seconds must be a non-negative integer: {stale_s!r}\n")
        return 2
    if not is_uint(init_grace_s):
        sys.stderr.write(
            f"error: --init-grace-seconds must be a non-negative integer: {init_grace_s!r}\n"
        )
        return 2
    if not is_uint(term_grace_s):
        sys.stderr.write(
            f"error: FROST_BENCH_LOCK_TERM_GRACE_SECS must be a non-negative integer: {term_grace_s!r}\n"
        )
        return 2

    timeout_secs = int(timeout_s)
    stale_secs = int(stale_s)
    init_grace_secs = int(init_grace_s)
    term_grace_secs = int(term_grace_s)

    lock_parent = os.path.dirname(lock_dir) or "."
    lock_base = os.path.basename(lock_dir)
    if not check_held:
        os.makedirs(lock_parent, exist_ok=True)
    lock_parent_phys = os.path.realpath(lock_parent)
    lock_dir_canon = f"/{lock_base}" if lock_parent_phys == "/" else os.path.join(lock_parent_phys, lock_base)
    flock_path = f"{lock_dir_canon}.flock"

    if check_held:
        return 0 if is_valid_reentrant(lock_dir_canon, flock_path) else 1

    if not cmd:
        usage(prog)

    if is_valid_reentrant(lock_dir_canon, flock_path):
        pass_fds: tuple[int, ...] = ()
        inherited_fd_s = os.environ.get("FROST_BENCH_LOCK_FD", "")
        if is_uint(inherited_fd_s):
            cand_fd = int(inherited_fd_s)
            if cand_fd > 2:
                try:
                    os.fstat(cand_fd)
                    pass_fds = (cand_fd,)
                except OSError:
                    pass_fds = ()
        proc = subprocess.run(cmd, check=False, pass_fds=pass_fds)
        return proc.returncode if proc.returncode >= 0 else 128 + (-proc.returncode)

    my_pid = os.getpid()
    owner_token = f"{my_pid}-{int(time.time())}-{secrets.token_hex(8)}"
    received_sig: list[tuple[int, int]] = []
    first_sig_mono: list[float | None] = [None]
    sig_count = 0
    owns_lock_dir = False
    flock_fd = -1
    wake_r = -1
    wake_w = -1
    prev_wakeup_fd = -1

    def on_sigchld(_signum: int, _frame: object) -> None:
        # C-level signal.set_wakeup_fd atomically writes SIGCHLD to wake_w.
        pass

    def on_signal(signum: int, _frame: object) -> None:
        nonlocal sig_count
        sig_count += 1
        code = 128 + signum
        if not received_sig:
            received_sig.append((signum, code))
        if first_sig_mono[0] is None:
            first_sig_mono[0] = time.monotonic()

    wake_r, wake_w = os.pipe()
    os.set_blocking(wake_r, False)
    os.set_blocking(wake_w, False)
    prev_wakeup_fd = signal.set_wakeup_fd(wake_w, warn_on_full_buffer=False)

    signal.signal(signal.SIGINT, on_signal)
    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGHUP, on_signal)
    signal.signal(signal.SIGCHLD, on_sigchld)

    def drain_wakeup() -> None:
        if wake_r < 0:
            return
        while True:
            try:
                chunk = os.read(wake_r, 4096)
                if not chunk:
                    break
            except BlockingIOError:
                break
            except OSError:
                break

    def cleanup() -> None:
        nonlocal owns_lock_dir, flock_fd, wake_r, wake_w, prev_wakeup_fd
        if owns_lock_dir:
            owner = read_owner(lock_dir_canon)
            if (owner.get("pid") == str(my_pid) and owner.get("token") == owner_token) or (
                not os.path.exists(os.path.join(lock_dir_canon, "owner"))
            ):
                shutil.rmtree(lock_dir_canon, ignore_errors=True)
            owns_lock_dir = False
        if flock_fd >= 0:
            # Close WITHOUT calling LOCK_UN: descendants inherit flock_fd so the
            # kernel retains exclusive flock ownership until the last descendant
            # exits, even if the supervisor is terminated by SIGKILL.
            try:
                os.close(flock_fd)
            except OSError:
                pass
            flock_fd = -1
        if wake_w >= 0:
            try:
                signal.set_wakeup_fd(prev_wakeup_fd)
            except (OSError, ValueError):
                pass
            prev_wakeup_fd = -1
            try:
                os.close(wake_w)
            except OSError:
                pass
            wake_w = -1
        if wake_r >= 0:
            try:
                os.close(wake_r)
            except OSError:
                pass
            wake_r = -1

    try:
        flock_fd = os.open(flock_path, os.O_CREAT | os.O_RDWR, 0o600)
        start_mono = time.monotonic()
        waited = False

        # Step 1: Acquire exclusive kernel flock (atomic on macOS BSD & Linux,
        # automatically released by the OS on SIGKILL/crash with zero mv races).
        while True:
            if received_sig:
                return received_sig[0][1]
            try:
                fcntl.flock(flock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError as exc:
                if exc.errno not in (errno.EACCES, errno.EAGAIN, errno.EWOULDBLOCK):
                    sys.stderr.write(f"error: bench-lock flock failed on {flock_path}: {exc}\n")
                    return 1
            elapsed = time.monotonic() - start_mono
            if elapsed >= timeout_secs:
                if os.path.exists(lock_dir_canon):
                    holder_pid = read_owner(lock_dir_canon).get("pid", "unknown")
                    detail = f"holder pid={holder_pid}"
                else:
                    detail = f"lock dir absent; escaped descendant may still hold {flock_path}"
                sys.stderr.write(
                    f"error: bench-lock timed out after {int(elapsed)}s waiting for "
                    f"{lock_dir_canon} ({detail})\n"
                )
                return 3
            if not waited:
                if os.path.exists(lock_dir_canon):
                    holder_pid = read_owner(lock_dir_canon).get("pid", "unknown")
                    detail = f"holder pid={holder_pid}"
                else:
                    detail = f"lock dir absent; escaped descendant may still hold {flock_path}"
                sys.stderr.write(
                    f"bench-lock: waiting on {lock_dir_canon} ({detail})\n"
                )
                waited = True
            time.sleep(0.05)

        # Step 2: Under exclusive kernel flock, cleanly reconcile any stale or
        # orphaned lock directory (e.g., from SIGKILL or external test setup).
        while os.path.exists(lock_dir_canon):
            if received_sig:
                return received_sig[0][1]
            owner = read_owner(lock_dir_canon)
            holder_pid_s = owner.get("pid", "")
            holder_epoch_s = owner.get("started_epoch", "")
            now_epoch = int(time.time())
            stale_reason = ""

            if is_uint(holder_pid_s):
                if not pid_is_alive(int(holder_pid_s)):
                    stale_reason = f"dead pid {holder_pid_s}"
                elif owner.get("protocol") == "flock-v1":
                    # Exclusive kernel flock ownership proves no active flock-v1
                    # supervisor or inherited descendant holds this lock; the
                    # recorded PID was reused after an untrappable crash.
                    stale_reason = f"orphaned lock (flock unheld; reused pid {holder_pid_s})"
                # Otherwise the recorded PID is live without protocol=flock-v1
                # (possible legacy mkdir holder): never reclaim regardless of age.
            elif os.path.isfile(os.path.join(lock_dir_canon, "owner")):
                if is_uint(holder_epoch_s) and stale_secs > 0 and (now_epoch - int(holder_epoch_s)) >= stale_secs:
                    stale_reason = f"aged lock ({now_epoch - int(holder_epoch_s)}s >= {stale_secs}s)"
                else:
                    try:
                        age = now_epoch - int(os.stat(lock_dir_canon).st_mtime)
                    except OSError:
                        age = init_grace_secs
                    if age >= init_grace_secs:
                        stale_reason = "invalid owner metadata"
            else:
                try:
                    age = now_epoch - int(os.stat(lock_dir_canon).st_mtime)
                except OSError:
                    age = init_grace_secs
                if age >= init_grace_secs:
                    stale_reason = "interrupted initialization"

            if stale_reason:
                shutil.rmtree(lock_dir_canon, ignore_errors=True)
                sys.stderr.write(f"bench-lock: reclaimed stale lock ({stale_reason})\n")
                break

            elapsed = time.monotonic() - start_mono
            if elapsed >= timeout_secs:
                holder_pid = holder_pid_s or "unknown"
                sys.stderr.write(
                    f"error: bench-lock timed out after {int(elapsed)}s waiting for "
                    f"{lock_dir_canon} (holder pid={holder_pid})\n"
                )
                return 3
            if not waited:
                sys.stderr.write(
                    f"bench-lock: waiting on {lock_dir_canon} (holder pid={holder_pid_s or 'unknown'})\n"
                )
                waited = True
            time.sleep(0.05)

        if received_sig:
            return received_sig[0][1]

        # Step 3: Publish lock directory and owner atomically; fail closed on any error.
        os.mkdir(lock_dir_canon, 0o700)
        owns_lock_dir = True
        now_epoch = int(time.time())
        now_utc = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(now_epoch))
        write_owner_atomic(lock_dir_canon, my_pid, owner_token, now_epoch, now_utc)
        if waited:
            sys.stderr.write(f"bench-lock: acquired {lock_dir_canon} after waiting\n")

        # Step 4: Execute wrapped command in its own process group with inherited
        # flock_fd; wait via non-blocking wakeup-pipe selector with zero polling
        # during normal execution and atomic signal handoff, then drain the
        # entire process group before removing lock_dir or closing flock_fd.
        drain_wakeup()
        child_env = os.environ.copy()
        child_env["FROST_BENCH_LOCK_HELD"] = owner_token
        child_env["FROST_BENCH_LOCK_HELD_DIR"] = lock_dir_canon
        child_env["FROST_BENCH_LOCK_FD"] = str(flock_fd)
        if received_sig:
            return received_sig[0][1]
        proc = subprocess.Popen(
            cmd,
            env=child_env,
            start_new_session=True,
            pass_fds=(flock_fd,),
        )
        child_pgid = proc.pid

        forwarded_initial = False
        escalated = False
        grace_deadline: float | None = None
        kill_deadline: float | None = None

        def advance_group_signals(now_mono: float, normal_drain: bool) -> float | None:
            nonlocal forwarded_initial, escalated, grace_deadline, kill_deadline
            if received_sig:
                if first_sig_mono[0] is None:
                    first_sig_mono[0] = now_mono
                if grace_deadline is None:
                    grace_deadline = first_sig_mono[0] + float(term_grace_secs)
                if not forwarded_initial:
                    forwarded_initial = True
                    if sig_count >= 2 or now_mono >= grace_deadline:
                        escalated = True
                        kill_deadline = now_mono + 5.0
                        fwd = signal.SIGKILL
                    else:
                        sig0 = received_sig[0][0]
                        # Forward SIGTERM when SIGINT arrives so backgrounded/non-interactive
                        # children that started with SIG_IGN on SIGINT terminate promptly.
                        fwd = signal.SIGTERM if sig0 == signal.SIGINT else sig0
                    try:
                        os.killpg(child_pgid, fwd)
                    except OSError:
                        pass
                elif not escalated and (sig_count >= 2 or now_mono >= grace_deadline):
                    escalated = True
                    kill_deadline = now_mono + 5.0
                    try:
                        os.killpg(child_pgid, signal.SIGKILL)
                    except OSError:
                        pass
                if not escalated:
                    return max(0.01, grace_deadline - now_mono)
                return None

            if normal_drain:
                if not forwarded_initial:
                    forwarded_initial = True
                    grace_deadline = now_mono + float(term_grace_secs)
                    if term_grace_secs <= 0:
                        escalated = True
                        kill_deadline = now_mono + 5.0
                        fwd = signal.SIGKILL
                    else:
                        fwd = signal.SIGTERM
                    try:
                        os.killpg(child_pgid, fwd)
                    except OSError:
                        pass
                elif not escalated and grace_deadline is not None and now_mono >= grace_deadline:
                    escalated = True
                    kill_deadline = now_mono + 5.0
                    try:
                        os.killpg(child_pgid, signal.SIGKILL)
                    except OSError:
                        pass
            return None

        sel = selectors.DefaultSelector()
        sel.register(wake_r, selectors.EVENT_READ)
        rc: int | None = None
        try:
            while True:
                rc = proc.poll()
                if rc is not None:
                    break

                timeout = advance_group_signals(time.monotonic(), normal_drain=False)
                events = sel.select(timeout=timeout)
                if events:
                    drain_wakeup()
        finally:
            sel.close()

        # Direct child is reaped; ensure every descendant in child_pgid has exited
        # before releasing lock_dir and closing flock_fd using the same unified
        # dispatch/escalation state. Bound post-SIGKILL drain so an EPERM/unkillable
        # descendant cannot spin forever.
        drain_failed = False
        while pgid_is_alive(child_pgid):
            now_mono = time.monotonic()
            advance_group_signals(now_mono, normal_drain=True)
            if escalated and kill_deadline is not None and now_mono >= kill_deadline:
                sys.stderr.write(
                    f"error: bench-lock process group {child_pgid} remained alive after SIGKILL\n"
                )
                drain_failed = True
                break
            time.sleep(0.02)

        if drain_failed:
            return 1
        if received_sig:
            return received_sig[0][1]
        return rc if rc >= 0 else 128 + (-rc)
    finally:
        cleanup()


if __name__ == "__main__":
    raise SystemExit(main())
PY
)

exec "$python_bin" -I -c "$py_supervisor" "$0" "$@"
