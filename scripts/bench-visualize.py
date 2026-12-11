#!/usr/bin/env python3
"""Offline deterministic benchmark visualizer for Frost.

Uses Python 3 standard library only (`python3 -I` safe). Emits:
  1. Sanitized, byte-deterministic relative SVGs under `--svg-dir`, each with a
     byte-stable provenance footer (short revision, dirty flag, rustc, CPU):
     - scaling-curves.svg  (same-revision log-X multi-size ns/op with min-max, n=7 bands)
     - speedup-ratios.svg  (same-revision symmetric log-ratio Control/Frost, wins & losses)
     - alloc-scaling.svg   (allocation-count & bytes-allocated bars from stats_alloc)
     - opt-deltas.svg      (before-vs-after optimization deltas, KEEP/REVERT & untimed rows)
  2. Self-contained offline HTML dashboard under `--html-dir/index.html`
     (zero external URLs, strict allowlist PII/path/hostname/UUID/timestamp stripping,
     safe local staged profile summaries, union explorer over baseline+candidate keys,
     and control-shift warnings).
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import html
import json
import math
import os
import re
import socket
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

# Strict allowlists for external JSON inputs so hostnames, paths, and timestamps
# never enter emitted SVGs or HTML dashboards.
ALLOWED_TAG_FIELDS = frozenset(
    {"name", "family", "crate", "op", "size", "role", "hit_rate", "tier", "tags"}
)
ALLOWED_DECISIONS = frozenset({"KEEP", "KEEP_ALLOC_UNVERIFIED", "REVERT", "BLOCKED"})
NATIVE_CSV_HEADER = (
    "case",
    "iterations",
    "median_ns",
    "min_ns",
    "max_ns",
    "sample_1_ns",
    "sample_2_ns",
    "sample_3_ns",
    "sample_4_ns",
    "sample_5_ns",
    "sample_6_ns",
    "sample_7_ns",
)

# Strict structural identifier patterns.
_RE_CASE_ID = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]{0,255}$")
_RE_IDENT = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.:-]{0,63}$")
_RE_HYP_ID = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.+-]{0,47}$")
_RE_BEAD_ID = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,31}$")
_RE_ALLOC_CASE = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_.:-]{0,119}$")
_RE_SAFE_LOCAL_HREF = re.compile(r"^[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*$")
_RE_SAFE_SYMBOL_SIMPLE = re.compile(
    r"^[_A-Za-z][_A-Za-z0-9]*(::([_A-Za-z][_A-Za-z0-9]*|\{\{closure\}\}|\{\{vtable\}\}))*$"
)
_RE_SAFE_SYMBOL_GENERIC = re.compile(r"^[<]?[_A-Za-z][_A-Za-z0-9:<>(), *&\[\]{}+>-]{0,179}$")
_RE_LLVM_SUFFIX = re.compile(r"\.llvm\.[0-9]+$")
_RE_HEX_ADDR = re.compile(r"^0x[0-9a-fA-F]+$")
_RE_REV_HEX = re.compile(r"^[0-9a-f]{40}$")
_RE_RUSTC_VER = re.compile(r"\brustc\s+([0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9._-]+)?)")
_RE_RUSTC_REL = re.compile(r"(?m)^release:\s*([0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9._-]+)?)\s*$")
_RE_CPU_MODEL = re.compile(r"^[A-Za-z0-9_()@., +-]{1,64}$")

# Redaction patterns for free-text fields (notes, symbols, guardrail strings, labels).
_RE_URL = re.compile(r"(?:https?|file|ftp)://[^\s\"'<>]+", re.IGNORECASE)
_RE_EMAIL = re.compile(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b")
_RE_UUID = re.compile(
    r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b"
)
_RE_ISO_TS = re.compile(
    r"\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\b"
)
_RE_RUN_ID = re.compile(r"\brun-\d{8}T\d{6}Z\.[A-Za-z0-9_-]+\b")
_RE_WIN_PATH = re.compile(r"\b[A-Za-z]:\\[^\s\"'<>|,;()]+")
_RE_UNIX_SYS_PATH = re.compile(
    r"(?<![A-Za-z0-9_.:-])/(?:Users|home|private|tmp|var|opt|etc|root|srv|mnt|Volumes|usr|Library)(?:/[^\s\"'<>|,;()]*)*"
)
_RE_UNIX_MULTI_PATH = re.compile(
    r"(?:^|(?<=[\s(\[=:,\"']))/(?:[^/\s\"'<>|,;()]+/)+[^/\s\"'<>|,;()]*"
)
_RE_IPV4 = re.compile(r"\b(?:\d{1,3}\.){3}\d{1,3}\b")
_RE_COMPILER_FLAGS = re.compile(
    r"(?:\b(?:RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS)=\S+|"
    r"--remap-path-prefix(?:=\S+|\s+\S+)|"
    r"--target-cpu=\S+|"
    r"(?:^|(?<=\s))-[CZLWD]\s*[A-Za-z0-9_.-]+=\S+)"
)
_RE_FQDN = re.compile(
    r"\b[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9-]{1,63})+\."
    r"(?:local|lan|home|internal|corp|arpa|com|net|org|io|dev|edu|gov|cloud|host|box|mac|localdomain|example|"
    r"int|prod|stage|staging|svc|cluster|private|office|vpn|compute)\b",
    re.IGNORECASE,
)
_RE_SIZE_TOK = re.compile(r"^n(\d+)$")
_RE_HIT_TOK = re.compile(r"^hit_(\d+)$")

NORMAL_FAMILIES_ORDERED = (
    ("ordered_map", "FrozenOrderedMap", "#1d4ed8"),
    ("ordered_bag", "FrozenOrderedBag", "#0f766e"),
    ("ordered_multimap", "FrozenOrderedMultimap", "#7c3aed"),
    ("bimap", "FrozenBimap (/512)", "#b45309"),
)

NORMAL_FAMILIES_HASHED = (
    ("hash_set", "FrozenHashSet", "#1d4ed8"),
    ("hash_map", "FrozenHashMap", "#0f766e"),
    ("hash_bag", "FrozenHashBag", "#7c3aed"),
    ("hash_multimap", "FrozenHashMultimap", "#b45309"),
)

PALETTE = (
    "#1d4ed8",
    "#0f766e",
    "#7c3aed",
    "#b45309",
    "#be123c",
    "#0369a1",
    "#4d7c0f",
    "#9333ea",
)


class InputValidationError(ValueError):
    """Raised when a required or explicitly supplied input file is malformed or non-publishable."""


def _redact_env_segments(text: str) -> str:
    """Redact HOME/USER env values strictly as whole path segments, never inside ordinary identifiers."""
    home_val = os.environ.get("HOME", "").rstrip("/\\")
    if home_val and len(home_val) >= 2:
        # Match HOME only as a full path prefix bounded by non-path chars or path separator.
        home_re = re.compile(
            r"(?:^|(?<=[\s(\[=:,\"']))" + re.escape(home_val) + r"(?=$|[/\\\s\"'<>|,;()])"
        )
        text = home_re.sub("[redacted-path]", text)
    for env_key in ("USER", "LOGNAME", "USERNAME"):
        user_val = os.environ.get(env_key, "")
        if not user_val or len(user_val) < 2:
            continue
        esc_u = re.escape(user_val)
        # Restrict USER redaction strictly to home-root prefixes (/Users/<u >, /home/<u>,
        # C:\Users\<u>, ~<u>) so slash-delimited tokens like "bag/map" are never altered.
        home_user_re = re.compile(
            r"(/Users/|/home/|[A-Za-z]:\\Users\\|~)" + esc_u + r"(?=[/\\]|$|[\s\"'<>|,;()])"
        )
        text = home_user_re.sub(r"\1[redacted-user]", text)
    return text


def _redact_local_hostname(text: str) -> str:
    """Redact the local machine hostname when it appears as a standalone host token."""
    try:
        host_full = socket.gethostname().strip()
    except OSError:
        return text
    candidates = []
    if host_full:
        candidates.append(host_full)
        short = host_full.split(".", 1)[0]
        # Only redact short hostnames that look like machine names (contain -/. or >= 6 chars)
        # and never match ordinary Frost collection names.
        if short and short != host_full and ("-" in short or len(short) >= 6):
            candidates.append(short)
    for host in candidates:
        if len(host) < 3:
            continue
        if host.lower() in {"localhost", "frost", "ordered", "hashed", "bimap", "interval", "filter", "prefix"}:
            continue
        host_re = re.compile(r"(?<![A-Za-z0-9_])" + re.escape(host) + r"(?![A-Za-z0-9_])")
        text = host_re.sub("[redacted-host]", text)
    return text


def sanitize_text(raw: Any, max_len: int = 160) -> str:
    """Strip paths, hostnames, UUIDs, timestamps, URLs, flags, control chars, and env path segments."""
    if raw is None:
        return ""
    text = str(raw)
    text = "".join(ch if (ch == " " or ch >= "\x20") else " " for ch in text)
    text = _RE_URL.sub("[redacted-url]", text)
    text = _RE_EMAIL.sub("[redacted-email]", text)
    text = _redact_env_segments(text)
    text = _RE_WIN_PATH.sub("[redacted-path]", text)
    text = _RE_UNIX_SYS_PATH.sub("[redacted-path]", text)
    text = _RE_UNIX_MULTI_PATH.sub("[redacted-path]", text)
    text = _RE_UUID.sub("[redacted-id]", text)
    text = _RE_ISO_TS.sub("[redacted-ts]", text)
    text = _RE_RUN_ID.sub("[redacted-run]", text)
    text = _RE_COMPILER_FLAGS.sub("[redacted-flag]", text)
    text = _RE_FQDN.sub("[redacted-host]", text)
    text = _RE_IPV4.sub("[redacted-ip]", text)
    text = _redact_local_hostname(text)
    text = " ".join(text.split())
    if len(text) > max_len:
        text = text[: max_len - 3] + "..."
    return text


def sanitize_ident(raw: Any, pattern: re.Pattern[str], fallback: str, max_len: int = 64) -> str:
    """Validate an identifier strictly against an allowlist regex."""
    if not isinstance(raw, str):
        return fallback
    val = raw.strip()
    if not val or len(val) > max_len:
        return fallback
    if _RE_UUID.search(val) or _RE_ISO_TS.search(val) or _RE_FQDN.search(val):
        return fallback
    if pattern.match(val):
        return val
    return fallback


def sanitize_symbol(raw: Any) -> str:
    """Conservatively allowlist Rust/C symbol names; bucket paths/hostnames/UUIDs wholesale."""
    if not isinstance(raw, str):
        return "<unresolved>"
    val = raw.strip()
    if not val or val == "unknown" or _RE_HEX_ADDR.match(val):
        return "<unresolved>"
    home_val = os.environ.get("HOME", "").rstrip("/\\")
    if home_val and len(home_val) >= 2 and home_val in val:
        return "<redacted>"
    if (
        "/" in val
        or "\\" in val
        or "@" in val
        or any(ord(c) < 0x20 for c in val)
        or _RE_URL.search(val)
        or _RE_UUID.search(val)
        or _RE_ISO_TS.search(val)
        or _RE_FQDN.search(val)
        or _RE_IPV4.search(val)
    ):
        return "<redacted>"
    clean = _RE_LLVM_SUFFIX.sub("", val)
    if len(clean) > 180:
        return "<unresolved>"
    if _RE_SAFE_SYMBOL_SIMPLE.match(clean):
        return clean
    if (
        "::" in clean
        and "." not in clean
        and _RE_SAFE_SYMBOL_GENERIC.match(clean)
        and not re.search(r"-(?!>)", clean)
    ):
        return clean
    if "." in clean or "-" in clean:
        return "<redacted>"
    return "<unresolved>"


def validate_safe_local_href(href: str) -> str:
    """Validate a local relative link href separately from HTML escaping."""
    if not href or href.startswith("/") or "\\" in href or ":" in href:
        raise InputValidationError(f"disallowed href destination: {href!r}")
    parts = href.split("/")
    if any(p in ("", ".", "..") for p in parts):
        raise InputValidationError(f"disallowed path traversal in href: {href!r}")
    if not _RE_SAFE_LOCAL_HREF.match(href):
        raise InputValidationError(f"href contains disallowed characters: {href!r}")
    return href


def esc(text: Any) -> str:
    return html.escape(sanitize_text(text, max_len=240), quote=True)


def safe_json_for_script(obj: Any) -> str:
    """Serialize JSON deterministically and escape sequences dangerous in <script>."""
    raw = json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return (
        raw.replace("&", "\\u0026")
        .replace("<", "\\u003c")
        .replace(">", "\\u003e")
        .replace("\u2028", "\\u2028")
        .replace("\u2029", "\\u2029")
    )


def format_ns(ns: float) -> str:
    if ns >= 1_000_000.0:
        return f"{ns / 1_000_000.0:.2f} ms"
    if ns >= 1_000.0:
        return f"{ns / 1_000.0:.2f} us"
    if ns >= 100.0:
        return f"{ns:.1f} ns"
    return f"{ns:.2f} ns"


def format_bytes(b: float) -> str:
    if b >= 1024.0 * 1024.0:
        return f"{b / (1024.0 * 1024.0):.2f} MiB"
    if b >= 1024.0:
        return f"{b / 1024.0:.1f} KiB"
    return f"{int(round(b))} B"


def format_ratio(r: float) -> str:
    if r >= 100.0:
        return f"{r:.0f}x"
    if r >= 10.0:
        return f"{r:.1f}x"
    if r < 0.01:
        return f"{r:.3f}x"
    return f"{r:.2f}x"


def infer_meta_from_case(case_name: str, crate_hint: str = "") -> dict[str, Any]:
    """Mirror crates/frost-test-support/src/bench.rs derive_case_meta fallback."""
    parts = case_name.split(".")
    tier = "scaling" if parts and parts[0] == "scaling" else "default"
    role = "frost"
    for p in parts:
        if (
            p
            in (
                "std",
                "std_hash_set",
                "std_hash_map",
                "std_hash_by_len",
                "btree",
                "btree_set",
                "btree_map",
                "btree_interval_set",
                "btree_interval_map",
                "btree_cyclic_control",
                "sorted_spans_control",
                "sorted_vec",
                "std_count",
                "control_count",
                "native_count",
                "control",
                "imbl_ord",
                "imbl_hash",
                "imbl_hash_rapid",
            )
            or p.endswith("_control")
            or p.startswith("std_")
        ):
            role = "control"
            break
    size: int | None = None
    hit_rate: int | None = None
    for p in parts:
        m = _RE_SIZE_TOK.match(p)
        if m and size is None:
            size = int(m.group(1))
        h = _RE_HIT_TOK.match(p)
        if h and hit_rate is None:
            hit_rate = int(h.group(1))
    family = (
        parts[1]
        if len(parts) > 1 and parts[0] in ("normal", "scaling")
        else (parts[0] if parts else "unknown")
    )
    op = parts[-1] if parts else "run"
    if hit_rate is not None and len(parts) >= 2 and parts[-1].startswith("hit_"):
        op = parts[-2]
    tags = sorted({t for t in (tier, role, family) if t})
    return {
        "name": case_name,
        "family": family,
        "crate": crate_hint or "unknown",
        "op": op,
        "size": size,
        "role": role,
        "hit_rate": hit_rate,
        "tier": tier,
        "tags": tags,
    }


def load_bench_tags(
    tags_root: Path | None,
) -> tuple[
    dict[str, dict[str, Any]],
    dict[str, str],
    dict[tuple[str, str, str], str],
    set[tuple[str, str]],
    set[str],
]:
    """Load bench-tags.json, bench-inventory.json control links, known (pkg, target) pairs, and canonical case IDs."""
    meta_by_case: dict[str, dict[str, Any]] = {}
    controls_by_case: dict[str, str] = {}
    controls_by_key: dict[tuple[str, str, str], str] = {}
    known_targets: set[tuple[str, str]] = set()
    canonical_cases: set[str] = set()
    if tags_root is None or not tags_root.is_dir():
        return meta_by_case, controls_by_case, controls_by_key, known_targets, canonical_cases
    crates_dir = tags_root / "crates"
    if not crates_dir.is_dir():
        return meta_by_case, controls_by_case, controls_by_key, known_targets, canonical_cases

    for tag_file in sorted(crates_dir.glob("*/verification/metadata/bench-tags.json")):
        try:
            payload = json.loads(tag_file.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(payload, dict) or payload.get("schema") != "frost-bench-tags/1":
            continue
        pkg = sanitize_ident(payload.get("package", ""), _RE_IDENT, "unknown")
        targets = payload.get("targets")
        if not isinstance(targets, dict):
            continue
        for target_name in sorted(targets.keys()):
            entries = targets[target_name]
            if not isinstance(entries, list):
                continue
            target_stem = Path(target_name).stem
            target_clean = sanitize_ident(target_stem, _RE_IDENT, "default")
            if pkg != "unknown" and target_clean != "default":
                known_targets.add((pkg, target_clean))
            for entry in entries:
                if not isinstance(entry, dict):
                    continue
                name = sanitize_ident(entry.get("name"), _RE_CASE_ID, "", max_len=256)
                if not name:
                    continue
                clean: dict[str, Any] = {}
                for k in ALLOWED_TAG_FIELDS:
                    if k in entry:
                        clean[k] = entry[k]
                clean["name"] = name
                clean["family"] = sanitize_ident(clean.get("family"), _RE_IDENT, "unknown")
                clean["crate"] = sanitize_ident(clean.get("crate"), _RE_IDENT, pkg)
                clean["target"] = target_clean
                clean["op"] = sanitize_ident(clean.get("op"), _RE_IDENT, "run")
                clean["role"] = sanitize_ident(clean.get("role"), _RE_IDENT, "frost", max_len=32)
                clean["tier"] = sanitize_ident(clean.get("tier"), _RE_IDENT, "default", max_len=32)
                sz = clean.get("size")
                clean["size"] = int(sz) if isinstance(sz, int) and not isinstance(sz, bool) else None
                hr = clean.get("hit_rate")
                clean["hit_rate"] = int(hr) if isinstance(hr, int) and not isinstance(hr, bool) else None
                raw_tags = clean.get("tags")
                if isinstance(raw_tags, list):
                    clean["tags"] = sorted(
                        {
                            t_clean
                            for t in raw_tags
                            for t_clean in (sanitize_ident(t, _RE_IDENT, ""),)
                            if t_clean
                        }
                    )
                else:
                    clean["tags"] = []
                meta_by_case[name] = clean
                canonical_cases.add(name)

    for inv_file in sorted(crates_dir.glob("*/verification/metadata/bench-inventory.json")):
        try:
            payload = json.loads(inv_file.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(payload, dict) or payload.get("schema") != "frost-bench-inventory/1":
            continue
        pkg_dir_name = inv_file.parent.parent.parent.name
        pkg_clean = sanitize_ident(pkg_dir_name, _RE_IDENT, "unknown")
        targets = payload.get("targets")
        if not isinstance(targets, dict):
            continue
        for target_name in sorted(targets.keys()):
            entries = targets[target_name]
            if not isinstance(entries, list):
                continue
            target_clean = sanitize_ident(Path(target_name).stem, _RE_IDENT, "default")
            if pkg_clean != "unknown" and target_clean != "default":
                known_targets.add((pkg_clean, target_clean))
            for entry in entries:
                if not isinstance(entry, dict):
                    continue
                name = sanitize_ident(entry.get("name"), _RE_CASE_ID, "", max_len=256)
                if name:
                    canonical_cases.add(name)
                ctrl = entry.get("control")
                if not name or not isinstance(ctrl, str) or ctrl in ("", "none", name):
                    continue
                ctrl_clean = sanitize_ident(ctrl, _RE_CASE_ID, "", max_len=256)
                if ctrl_clean:
                    controls_by_case[name] = ctrl_clean
                    controls_by_key[(pkg_clean, target_clean, name)] = ctrl_clean

    return meta_by_case, controls_by_case, controls_by_key, known_targets, canonical_cases


def load_provenance(source_path: Path) -> dict[str, str]:
    """Load strictly allowlisted provenance metadata (short_sha, dirty, rustc, cpu_model).

    Reads either allowlisted `*.provenance.json` / `provenance.json` sidecars or
    private `*.host.json` / `host.json` sidecars, never emitting timestamps,
    host paths, or raw RUSTFLAGS.
    """
    search_root = source_path.parent if source_path.is_file() else source_path
    dirs: list[Path] = []
    if (search_root / "native").is_dir():
        dirs.append(search_root / "native")
    dirs.append(search_root)

    candidates: list[Path] = []
    for d in dirs:
        candidates.extend(sorted(d.glob("*.provenance.json")))
        if (d / "provenance.json").is_file():
            candidates.append(d / "provenance.json")
    if not candidates:
        for d in dirs:
            candidates.extend(sorted(d.glob("*.host.json")))
            if (d / "host.json").is_file():
                candidates.append(d / "host.json")

    revs: set[str] = set()
    dirty_vals: set[str] = set()
    rustcs: set[str] = set()
    cpus: set[str] = set()

    for fp in sorted({p.resolve() for p in candidates}):
        try:
            doc = json.loads(fp.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(doc, dict):
            continue

        raw_rev = doc.get("source_revision")
        if isinstance(raw_rev, str):
            rev_s = raw_rev.strip().lower()
            if _RE_REV_HEX.match(rev_s):
                revs.add(rev_s)

        raw_dirty = doc.get("source_dirty")
        if isinstance(raw_dirty, bool):
            dirty_vals.add("true" if raw_dirty else "false")
        elif isinstance(raw_dirty, str) and raw_dirty.strip().lower() in ("true", "false"):
            dirty_vals.add(raw_dirty.strip().lower())

        raw_rustc = doc.get("rustc") or doc.get("rustc_verbose") or doc.get("rustc_version") or ""
        if isinstance(raw_rustc, str):
            m = _RE_RUSTC_VER.search(raw_rustc) or _RE_RUSTC_REL.search(raw_rustc)
            if m:
                rustcs.add(f"rustc {m.group(1)}")

        raw_cpu = doc.get("cpu_model") or ""
        if isinstance(raw_cpu, str):
            cpu_clean = sanitize_text(raw_cpu, max_len=64)
            if (
                cpu_clean
                and cpu_clean != "unknown"
                and "[redacted" not in cpu_clean
                and _RE_CPU_MODEL.match(cpu_clean)
            ):
                cpus.add(cpu_clean)

    if len(revs) == 1:
        short_sha = next(iter(revs))[:8]
    elif len(revs) > 1:
        short_sha = "mixed"
    else:
        short_sha = "unknown"

    if "true" in dirty_vals:
        dirty_str = "true"
    elif "false" in dirty_vals:
        dirty_str = "false"
    else:
        dirty_str = "unknown"

    rustc_str = sorted(rustcs)[0] if len(rustcs) == 1 else ("mixed" if rustcs else "rustc unknown")
    cpu_str = sorted(cpus)[0] if len(cpus) == 1 else ("mixed" if cpus else "cpu unknown")

    return {
        "short_sha": short_sha,
        "source_dirty": dirty_str,
        "rustc": rustc_str,
        "cpu_model": cpu_str,
        "footer": f"Provenance: rev={short_sha} dirty={dirty_str} | {rustc_str} | {cpu_str}",
    }


def _pkg_and_target_from_filename(path: Path) -> tuple[str, str]:
    stem = path.stem
    if "." in stem:
        prefix, target = stem.split(".", 1)
        if prefix.startswith("frost-"):
            return (
                sanitize_ident(prefix, _RE_IDENT, "unknown"),
                sanitize_ident(target, _RE_IDENT, "default"),
            )
    return "", ""


def _csv_source_revision(csv_path: Path) -> str:
    """Read full validated 40-hex source_revision from the CSV's sibling provenance/host sidecar."""
    sidecar_candidates = [
        csv_path.with_suffix(".provenance.json"),
        csv_path.with_suffix(".host.json"),
        csv_path.parent / "provenance.json",
        csv_path.parent / "host.json",
    ]
    for fp in sidecar_candidates:
        if not fp.is_file():
            continue
        try:
            doc = json.loads(fp.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(doc, dict) and isinstance(doc.get("source_revision"), str):
            rev_s = doc["source_revision"].strip().lower()
            if _RE_REV_HEX.match(rev_s):
                return rev_s
    return ""


def load_native_csv_dir(
    root: Path,
    tags_index: dict[str, dict[str, Any]],
    *,
    require_single_revision: bool = True,
) -> tuple[dict[tuple[str, str, str], dict[str, Any]], dict[str, dict[str, Any]]]:
    """Strictly load all 12-column publishable native benchmark CSVs under root.

    Rejects quick-mode / commented CSVs, malformed headers, wrong column counts,
    invalid case identifiers, non-positive timings, duplicate rows, and (when
    require_single_revision is True) conflicting per-file source revisions inside
    one dataset before any output is written.
    """
    csv_files: list[Path] = []
    if root.is_file():
        csv_files = [root]
    elif root.is_dir():
        native_dir = root / "native"
        if native_dir.is_dir():
            csv_files = sorted(p.resolve() for p in native_dir.glob("*.csv"))
        else:
            csv_files = sorted(
                p.resolve() for p in root.glob("*.csv") if p.name != "sota-comparisons.csv"
            )
    else:
        raise InputValidationError(f"benchmark input path not found: {root}")

    if not csv_files:
        raise InputValidationError(f"no native benchmark CSV files found under {root}")

    keyed_rows: dict[tuple[str, str, str], dict[str, Any]] = {}
    by_case: dict[str, dict[str, Any]] = {}
    dataset_revs: set[str] = set()
    has_unknown_rev = False

    for csv_path in csv_files:
        csv_rev = _csv_source_revision(csv_path)
        if csv_rev:
            dataset_revs.add(csv_rev)
        else:
            has_unknown_rev = True
        if require_single_revision and (len(dataset_revs) > 1 or (dataset_revs and has_unknown_rev)):
            revs_desc = sorted(dataset_revs) + (["<unknown>"] if has_unknown_rev else [])
            raise InputValidationError(
                f"conflicting source_revision values in dataset {root}: {revs_desc}"
            )
        try:
            raw_text = csv_path.read_text(encoding="utf-8")
        except OSError as exc:
            raise InputValidationError(f"cannot read CSV {csv_path.name}: {exc}") from exc

        lines = [ln.rstrip("\r") for ln in raw_text.splitlines()]
        non_empty = [(idx, ln) for idx, ln in enumerate(lines, start=1) if ln.strip()]
        if not non_empty:
            raise InputValidationError(f"empty benchmark CSV: {csv_path.name}")

        for line_no, ln in non_empty:
            if ln.lstrip().startswith("#"):
                raise InputValidationError(
                    f"non-publishable or comment line rejected in {csv_path.name}:{line_no}"
                )
            if ln.startswith("case\t"):
                raise InputValidationError(
                    f"inventory TSV line rejected in native CSV {csv_path.name}:{line_no}"
                )

        hdr_cols = tuple(h.strip() for h in non_empty[0][1].split(","))
        if hdr_cols != NATIVE_CSV_HEADER:
            raise InputValidationError(
                f"invalid native 12-column CSV header in {csv_path.name}: {non_empty[0][1][:80]}"
            )
        if len(non_empty) < 2:
            raise InputValidationError(f"zero timed CSV rows in {csv_path.name}")

        file_pkg, file_target = _pkg_and_target_from_filename(csv_path)
        seen_in_file: set[str] = set()

        for line_no, ln in non_empty[1:]:
            cols = ln.split(",")
            if len(cols) != 12:
                raise InputValidationError(
                    f"malformed CSV row in {csv_path.name}:{line_no} (expected 12 columns, got {len(cols)})"
                )
            case_raw = cols[0].strip()
            case_name = sanitize_ident(case_raw, _RE_CASE_ID, "", max_len=256)
            if not case_name or case_name != case_raw:
                raise InputValidationError(
                    f"invalid case identifier in {csv_path.name}:{line_no}: {case_raw!r}"
                )
            if case_name in seen_in_file:
                raise InputValidationError(
                    f"duplicate case identifier in {csv_path.name}:{line_no}: {case_name}"
                )
            seen_in_file.add(case_name)

            try:
                iterations = int(cols[1].strip())
                nums = [float(c.strip()) for c in cols[2:]]
            except ValueError as exc:
                raise InputValidationError(
                    f"invalid numeric field in {csv_path.name}:{line_no}"
                ) from exc

            median_ns, min_ns, max_ns = nums[0], nums[1], nums[2]
            if iterations <= 0 or not all(math.isfinite(x) for x in nums):
                raise InputValidationError(
                    f"non-finite or non-positive iteration/timing in {csv_path.name}:{line_no}"
                )
            if median_ns <= 0.0 or min_ns < 0.0 or max_ns <= 0.0 or any(x < 0.0 for x in nums[3:]):
                raise InputValidationError(
                    f"invalid timing field in {csv_path.name}:{line_no}"
                )

            meta = tags_index.get(case_name)
            if meta is None:
                meta = infer_meta_from_case(case_name, crate_hint=file_pkg)
            else:
                meta = dict(meta)
                if file_pkg and meta.get("crate") in ("", "unknown"):
                    meta["crate"] = file_pkg

            pkg = file_pkg or meta["crate"] or "unknown"
            target = file_target or meta.get("target") or "default"
            row_key = (pkg, target, case_name)
            if row_key in keyed_rows:
                raise InputValidationError(
                    f"duplicate benchmark row key {row_key} across CSVs in {root}"
                )
            record = {
                "case": case_name,
                "package": pkg,
                "target": target,
                "source_revision": csv_rev,
                "source_csv": str(csv_path),
                "iterations": iterations,
                "median_ns": median_ns,
                "min_ns": min_ns,
                "max_ns": max_ns,
                "family": meta["family"],
                "crate": pkg,
                "op": meta["op"],
                "size": meta["size"],
                "role": meta["role"],
                "hit_rate": meta["hit_rate"],
                "tier": meta["tier"],
                "tags": list(meta["tags"]),
            }
            keyed_rows[row_key] = record
            by_case[case_name] = record

    return keyed_rows, by_case


def _opt_int(val: Any) -> int | None:
    if val is None or val == "":
        return None
    if isinstance(val, bool):
        return None
    try:
        return int(float(val))
    except (TypeError, ValueError):
        return None


def load_alloc_inputs(paths: list[str]) -> list[dict[str, Any]]:
    """Load allocation accounting baselines from CSV or JSON files/directories."""
    files: list[Path] = []
    for raw in paths:
        for part in raw.split(","):
            part = part.strip()
            if not part:
                continue
            p = Path(part)
            if not p.exists():
                raise InputValidationError(f"allocation input path not found: {p}")
            if p.is_dir():
                files.extend(sorted(p.glob("*.json")))
                files.extend(sorted(p.glob("*.csv")))
            elif p.is_file():
                files.append(p)
    entries: dict[str, dict[str, Any]] = {}
    for fp in sorted({f.resolve() for f in files}):
        try:
            text = fp.read_text(encoding="utf-8")
        except OSError as exc:
            raise InputValidationError(f"cannot read allocation input {fp.name}: {exc}") from exc
        if fp.suffix.lower() == ".json":
            try:
                data = json.loads(text)
            except json.JSONDecodeError as exc:
                raise InputValidationError(f"malformed allocation JSON {fp.name}: {exc}") from exc
            items = (
                data.get("cases", [])
                if isinstance(data, dict)
                else (data if isinstance(data, list) else None)
            )
            if items is None:
                raise InputValidationError(f"unsupported allocation JSON schema in {fp.name}")
            for item in items:
                if not isinstance(item, dict):
                    raise InputValidationError(f"malformed allocation item in {fp.name}")
                raw_name = item.get("case") or item.get("name") or ""
                name = sanitize_ident(raw_name, _RE_ALLOC_CASE, "", max_len=120)
                if not name:
                    raise InputValidationError(f"invalid allocation case name in {fp.name}: {raw_name!r}")
                try:
                    allocs = int(item.get("allocs", item.get("allocations", 0)))
                    reallocs = int(item.get("reallocs", item.get("reallocations", 0)))
                    nbytes = int(item.get("bytes", item.get("bytes_allocated", 0)))
                except (TypeError, ValueError) as exc:
                    raise InputValidationError(f"invalid allocation numbers in {fp.name}") from exc
                entries[name] = {
                    "case": name,
                    "allocs": max(0, allocs),
                    "reallocs": max(0, reallocs),
                    "bytes": max(0, nbytes),
                    "max_allocs": _opt_int(item.get("max_allocs")),
                    "max_reallocs": _opt_int(item.get("max_reallocs")),
                    "max_bytes": _opt_int(item.get("max_bytes")),
                }
        else:
            lines = [ln.rstrip("\r") for ln in text.splitlines() if ln.strip() and not ln.lstrip().startswith("#")]
            if len(lines) < 2:
                raise InputValidationError(f"empty allocation CSV: {fp.name}")
            reader = csv.DictReader(lines)
            for rec in reader:
                raw_name = rec.get("case") or rec.get("name") or ""
                name = sanitize_ident(raw_name, _RE_ALLOC_CASE, "", max_len=120)
                if not name:
                    raise InputValidationError(f"invalid allocation case name in {fp.name}: {raw_name!r}")
                try:
                    allocs = int(float(rec.get("allocs") or rec.get("allocations") or 0))
                    reallocs = int(float(rec.get("reallocs") or rec.get("reallocations") or 0))
                    nbytes = int(float(rec.get("bytes") or rec.get("bytes_allocated") or 0))
                except (TypeError, ValueError) as exc:
                    raise InputValidationError(f"invalid allocation CSV numbers in {fp.name}") from exc
                entries[name] = {
                    "case": name,
                    "allocs": max(0, allocs),
                    "reallocs": max(0, reallocs),
                    "bytes": max(0, nbytes),
                    "max_allocs": _opt_int(rec.get("max_allocs")),
                    "max_reallocs": _opt_int(rec.get("max_reallocs")),
                    "max_bytes": _opt_int(rec.get("max_bytes")),
                }
    return [entries[k] for k in sorted(entries.keys())]


def _parse_opt_positive_float(raw: str | None) -> float | None:
    if raw is None:
        return None
    s = raw.strip()
    if not s or s.upper() == "NA":
        return None
    try:
        val = float(s)
    except ValueError:
        return None
    if not math.isfinite(val) or val <= 0.0:
        return None
    return val


_RE_GUARDRAIL_PCT = re.compile(r"^([+-]?[0-9]+(?:\.[0-9]+)?)%$")
_ALLOWED_BPK_METRICS: frozenset[str] = frozenset(
    {
        "bpk",
        "bpk_index",
        "bpk_0..N",
        "bpk_seam",
        "bpk_clustered",
        "bpk_gap16",
        "bpk_random_u64",
        "bpk_sequential",
        "bpk_fuse8",
        "bpk_fuse16",
        "bpk_xor8",
        "bpk_xor16",
        "bpk_bloom",
        "bpk_mphf",
        "bpk_elias_fano",
    }
)
_RE_BPK_SEED_TAIL = re.compile(r"^(.*)_seed([0-9]{1,4})$")
_RE_GUARDRAIL_BPK = re.compile(
    r"^([A-Za-z0-9_.]+):([0-9]+(?:\.[0-9]+)?[<>]=?[0-9]+(?:\.[0-9]+)?)$"
)


def parse_guardrail_field(
    raw: str | None, registered_cases: set[str]
) -> tuple[str | None, float | None, str]:
    """Parse worst_guardrail_and_delta strictly into (case_id, delta_pct, display).

    Accepts only 'none', '<registered_case_id>:<signed_pct>%', or allowlisted
    structured footprint bounds ('<allowed_bpk_metric>[_seedN]:<num><op><num>').
    Any unregistered token, bare hostname, or free-text suffix is omitted so raw
    input never reaches emitted SVGs or HTML.
    """
    text = (raw or "").strip()
    if not text or re.match(r"^none(?::0(?:\.0+)?%)?$", text, flags=re.IGNORECASE):
        return None, None, "none:0.0%"
    m_bpk = _RE_GUARDRAIL_BPK.match(text)
    if m_bpk:
        metric_id, bound_expr = m_bpk.group(1), m_bpk.group(2)
        m_seed = _RE_BPK_SEED_TAIL.match(metric_id)
        base_metric = m_seed.group(1) if m_seed else metric_id
        if base_metric in _ALLOWED_BPK_METRICS:
            return None, None, f"{metric_id}:{bound_expr}"
        return None, None, "none"
    if ":" in text:
        cand_case, cand_delta = text.rsplit(":", 1)
        m_pct = _RE_GUARDRAIL_PCT.match(cand_delta.strip())
        if m_pct and _RE_CASE_ID.match(cand_case):
            delta_val = float(m_pct.group(1))
            if math.isfinite(delta_val) and cand_case in registered_cases:
                return cand_case, delta_val, f"{cand_case}:{m_pct.group(1)}%"
    return None, None, "none"


def load_results_tsvs(
    paths: list[str], registered_cases: set[str] | None = None
) -> list[dict[str, Any]]:
    """Load unified optimization TSV ledger rows (preserving KEEP, REVERT, BLOCKED, untimed)."""
    known_cases = registered_cases or set()
    files: list[Path] = []
    for raw in paths:
        for part in raw.split(","):
            part = part.strip()
            if not part:
                continue
            p = Path(part)
            if not p.exists():
                raise InputValidationError(f"results TSV path not found: {p}")
            if p.is_file():
                files.append(p)
            elif p.is_dir():
                files.extend(sorted(p.glob("*.tsv")))
    rows: list[dict[str, Any]] = []
    for fp in sorted({f.resolve() for f in files}):
        try:
            text = fp.read_text(encoding="utf-8")
        except OSError as exc:
            raise InputValidationError(f"cannot read results TSV {fp.name}: {exc}") from exc
        lines = [ln.rstrip("\r") for ln in text.splitlines() if ln.strip()]
        if len(lines) < 2:
            raise InputValidationError(f"empty results TSV: {fp.name}")
        reader = csv.DictReader(lines, delimiter="\t")
        for idx, rec in enumerate(reader):
            raw_hyp = (rec.get("hyp_id") or "").strip()
            raw_case = (rec.get("primary_case") or "").strip()
            if not raw_hyp and not raw_case:
                continue
            hyp_id = sanitize_ident(raw_hyp, _RE_HYP_ID, "unknown", max_len=48)
            bead_id = sanitize_ident(rec.get("bead_id") or "", _RE_BEAD_ID, "UNSET", max_len=32)
            raw_dec = (rec.get("decision") or "").strip().upper()
            decision = raw_dec if raw_dec in ALLOWED_DECISIONS else "UNKNOWN"
            bench_target = sanitize_ident(rec.get("bench_target") or "", _RE_IDENT, "unknown")
            primary_case = sanitize_ident(raw_case, _RE_CASE_ID, sanitize_text(raw_case, 120), max_len=120)
            iter_val = sanitize_ident(rec.get("iter") or "", _RE_IDENT, str(idx + 1), max_len=16)

            before_ns = _parse_opt_positive_float(rec.get("before_ns"))
            after_ns = _parse_opt_positive_float(rec.get("after_ns"))
            speedup = _parse_opt_positive_float(rec.get("speedup_ratio"))

            # Untimed rows (after_ns missing/0/NA or speedup_ratio missing/0/NA) must NEVER
            # be silently turned into 1.00x.
            untimed = after_ns is None or (speedup is None and before_ns is None)
            if not untimed and speedup is None and before_ns is not None and after_ns is not None:
                speedup = before_ns / after_ns
            if untimed:
                speedup = None

            allocs_raw = (rec.get("allocs_before_after") or "NA").strip()
            bytes_raw = (rec.get("bytes_before_after") or "NA").strip()
            allocs_ba = (
                allocs_raw
                if re.match(r"^(?:[0-9]+(?:/|->)[0-9]+|NA|n/a)$", allocs_raw)
                else "NA"
            )
            bytes_ba = (
                bytes_raw
                if re.match(r"^(?:[0-9]+(?:/|->)[0-9]+|NA|n/a)$", bytes_raw)
                else "NA"
            )
            guard_case, guard_delta, guard_clean = parse_guardrail_field(
                rec.get("worst_guardrail_and_delta"), known_cases
            )

            rows.append(
                {
                    "seq": idx,
                    "iter": iter_val,
                    "hyp_id": hyp_id,
                    "bead_id": bead_id,
                    "decision": decision,
                    "bench_target": bench_target,
                    "primary_case": primary_case,
                    "before_ns": before_ns,
                    "after_ns": after_ns,
                    "speedup_ratio": speedup,
                    "untimed": untimed,
                    "allocs_before_after": allocs_ba,
                    "bytes_before_after": bytes_ba,
                    "guardrail_case": guard_case,
                    "guardrail_delta_pct": guard_delta,
                    "worst_guardrail_and_delta": guard_clean,
                }
            )
    rows.sort(
        key=lambda r: (
            int(r["iter"]) if r["iter"].isdigit() else 999999,
            r["seq"],
            r["hyp_id"],
            r["primary_case"],
            r["decision"],
        )
    )
    return rows


def _validated_profile_label_from_observation(
    obs_path: Path,
    root_resolved: Path,
    known_targets: set[tuple[str, str]],
) -> str | None:
    """Derive a deterministic label solely from real bench-profile.sh observation.json
    metadata verified against known workspace (package, bench_target) pairs."""
    if not obs_path.is_file() or not known_targets:
        return None
    try:
        resolved_obs = obs_path.resolve()
        if not resolved_obs.is_relative_to(root_resolved):
            return None
        doc = json.loads(resolved_obs.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    if not isinstance(doc, dict) or doc.get("schema") != "frost-bench-profile-observation/v1":
        return None
    # Real producer emits target as a target-triple string, with bench_pkg + bench_target at top level.
    target_triple = doc.get("target")
    if target_triple is not None and not isinstance(target_triple, str):
        return None
    raw_pkg = doc.get("bench_pkg")
    raw_bench = doc.get("bench_target")
    if not isinstance(raw_pkg, str) or not isinstance(raw_bench, str):
        return None
    pkg = sanitize_ident(raw_pkg, _RE_IDENT, "")
    bench = sanitize_ident(raw_bench, _RE_IDENT, "")
    if not pkg or not bench or pkg != raw_pkg.strip() or bench != raw_bench.strip():
        return None
    if (pkg, bench) in known_targets:
        return f"{pkg}/{bench}"
    return None


def discover_and_stage_profile_summaries(
    profile_dir: Path | None,
    known_targets: set[tuple[str, str]] | None = None,
) -> tuple[list[dict[str, Any]], dict[str, str]]:
    """Discover top-symbols.tsv strictly inside profile_dir and build safe local copies.

    Returns (profile_entries, staged_local_files_rel_to_html_dir).
    Never emits external relative paths, directory basenames, mktemp suffixes,
    or raw unsanitized symbols.
    """
    entries: list[dict[str, Any]] = []
    staged_files: dict[str, str] = {}
    if profile_dir is None:
        return entries, staged_files
    if not profile_dir.is_dir():
        raise InputValidationError(f"profile directory not found: {profile_dir}")

    root_resolved = profile_dir.resolve()
    discovered: list[tuple[str, str, str, list[str]]] = []
    for tsv in sorted(root_resolved.rglob("top-symbols.tsv")):
        resolved_tsv = tsv.resolve()
        # Strict parent-directory containment check (blocks symlinks escaping profile_dir).
        if not resolved_tsv.is_relative_to(root_resolved):
            continue
        try:
            raw_lines = resolved_tsv.read_text(encoding="utf-8").splitlines()
        except OSError:
            continue

        sanitized_rows: list[tuple[str, str, str]] = []
        for ln in raw_lines[1:]:
            if not ln.strip() or ln.lstrip().startswith("#"):
                continue
            cols = ln.split("\t")
            if len(cols) < 3:
                continue
            samples_s = cols[0].strip()
            pct_s = cols[1].strip()
            if not re.match(r"^[0-9]+$", samples_s) or not re.match(r"^[0-9]+(?:\.[0-9]+)?%?$", pct_s):
                continue
            sym = sanitize_symbol(cols[2])
            sanitized_rows.append((samples_s, pct_s, sym))

        out_lines = ["samples\tpct\tsymbol"] + [f"{s}\t{p}\t{sym}" for s, p, sym in sanitized_rows]
        content = "\n".join(out_lines) + "\n"
        content_hash = hashlib.sha256(content.encode("utf-8")).hexdigest()
        obs_label = _validated_profile_label_from_observation(
            resolved_tsv.parent / "observation.json",
            root_resolved,
            known_targets or set(),
        )
        top_syms = [f"{sym} ({pct})" for _, pct, sym in sanitized_rows[:5]]
        # Sort by validated benchmark ID (or "" for fallback) + content hash so
        # renaming capture directories yields byte-identical output.
        discovered.append((obs_label or "", content_hash, content, top_syms))

    discovered.sort(key=lambda item: (item[0] == "", item[0], item[1]))
    label_counts: dict[str, int] = {}
    for base_label, _, _, _ in discovered:
        if base_label:
            label_counts[base_label] = label_counts.get(base_label, 0) + 1
    seen_labels: dict[str, int] = {}

    for idx, (base_label, _, content, top_syms) in enumerate(discovered, start=1):
        local_rel = validate_safe_local_href(f"profiles/profile-{idx:02d}-top-symbols.tsv")
        staged_files[local_rel] = content
        if base_label:
            if label_counts[base_label] > 1:
                seen_labels[base_label] = seen_labels.get(base_label, 0) + 1
                label = f"{base_label} #{seen_labels[base_label]}"
            else:
                label = base_label
        else:
            label = f"profile-{idx:02d}"
        entries.append({"label": label, "local_href": local_rel, "top_symbols": top_syms})

    return entries, staged_files


def detect_control_shifts(
    baseline_keyed: dict[tuple[str, str, str], dict[str, Any]],
    candidate_keyed: dict[tuple[str, str, str], dict[str, Any]],
    threshold_pct: float,
) -> list[dict[str, Any]]:
    """Flag native control cases whose median shifted beyond threshold_pct between archives."""
    if not candidate_keyed:
        return []
    shifts: list[dict[str, Any]] = []
    for key in sorted(set(baseline_keyed.keys()) & set(candidate_keyed.keys())):
        b = baseline_keyed[key]
        c = candidate_keyed[key]
        if b.get("role") != "control" and c.get("role") != "control":
            continue
        b_ns = b["median_ns"]
        c_ns = c["median_ns"]
        if b_ns <= 0.0 or c_ns <= 0.0:
            continue
        shift_pct = abs(c_ns - b_ns) / b_ns * 100.0
        if shift_pct > threshold_pct:
            shifts.append(
                {
                    "case": b["case"],
                    "package": b["package"],
                    "target": b["target"],
                    "family": b["family"],
                    "baseline_ns": round(b_ns, 3),
                    "candidate_ns": round(c_ns, 3),
                    "factor": round(c_ns / b_ns, 3),
                    "shift_pct": round(shift_pct, 2),
                    "direction": "slower" if c_ns > b_ns else "faster",
                }
            )
    shifts.sort(key=lambda s: (-s["shift_pct"], s["case"]))
    return shifts


def lookup_divisor(family: str) -> float:
    return 512.0 if family == "bimap" else 256.0


def extract_normal_scaling_series(
    rows: dict[str, dict[str, Any]],
) -> tuple[dict[str, list[dict[str, float]]], dict[str, list[dict[str, float]]]]:
    """Collect (N, ns/op median/min/max) points for normal/scaling hit_50 lookups in ONE dataset."""
    frost_pts: dict[str, dict[int, dict[str, float]]] = {}
    std_pts: dict[str, dict[int, dict[str, float]]] = {}
    for case_name in sorted(rows.keys()):
        r = rows[case_name]
        parts = case_name.split(".")
        if len(parts) < 5 or parts[0] not in ("normal", "scaling"):
            continue
        fam = parts[1]
        m = _RE_SIZE_TOK.match(parts[2])
        if not m:
            continue
        size = int(m.group(1))
        if size <= 0:
            continue
        role_tok = parts[3]
        rest = ".".join(parts[4:])
        if rest != "lookup.hit_50":
            continue
        div = lookup_divisor(fam)
        pt = {
            "n": float(size),
            "median": r["median_ns"] / div,
            "min": r["min_ns"] / div,
            "max": r["max_ns"] / div,
        }
        target_map = frost_pts if role_tok == "frost" else (std_pts if role_tok == "std" else None)
        if target_map is None:
            continue
        fam_bucket = target_map.setdefault(fam, {})
        if size not in fam_bucket or parts[0] == "normal":
            fam_bucket[size] = pt

    def _to_sorted(src: dict[str, dict[int, dict[str, float]]]) -> dict[str, list[dict[str, float]]]:
        return {fam: [pts[n] for n in sorted(pts.keys())] for fam, pts in sorted(src.items())}

    return _to_sorted(frost_pts), _to_sorted(std_pts)


def _fallback_control_for_case(case_name: str, rows: dict[str, dict[str, Any]]) -> str | None:
    """Structural Frost->control pairing fallback when bench-inventory.json is absent."""
    if ".frost." in case_name:
        ctrl = case_name.replace(".frost.", ".std.", 1)
        if ctrl in rows:
            return ctrl
    if case_name.endswith(".frost_count"):
        prefix = case_name[: -len(".frost_count")]
        for suffix in (".std_count", ".control_count", ".native_count"):
            ctrl = prefix + suffix
            if ctrl in rows:
                return ctrl
    exotic_swaps = (
        (".mphf_map.", ".std_hash_map."),
        (".mphf_set.", ".std_hash_set."),
        (".fuse8.may_contain", ".std_hash_set.contains"),
        (".fuse16.may_contain", ".std_hash_set.contains"),
        (".xor8.may_contain", ".std_hash_set.contains"),
        (".xor16.may_contain", ".std_hash_set.contains"),
        (".blocked_bloom_b10.may_contain", ".std_hash_set.contains"),
        (".fuse8.build", ".std_hash_set.build"),
        (".fuse16.build", ".std_hash_set.build"),
        (".xor8.build", ".std_hash_set.build"),
        (".xor16.build", ".std_hash_set.build"),
        (".interval_tree.", ".sorted_spans_control."),
        (".interval_set.", ".btree_interval_set."),
        (".interval_map.", ".btree_interval_map."),
        (".frozen_prefix_set.", ".btree_set."),
    )
    for src, dst in exotic_swaps:
        if src in case_name:
            ctrl = case_name.replace(src, dst, 1)
            if ctrl in rows:
                return ctrl
    if case_name.startswith("ef."):
        for pref in ("sorted_vec.", "btree."):
            ctrl = pref + case_name[3:]
            if ctrl in rows:
                return ctrl
    return None


def _short_case_label(case_name: str, family: str) -> str:
    """Build a compact readable bar label from a validated benchmark case ID."""
    lbl = case_name
    for prefix in ("normal.", "scaling.", "interval_idx."):
        if lbl.startswith(prefix):
            lbl = lbl[len(prefix) :]
            break
    lbl = lbl.replace(".frost.", " ").replace(".frozen_prefix_set.", " ")
    # Collapse verbose factory parameter strings while preserving family + layout + op.
    if "factory_" in lbl and ";" in lbl:
        head = lbl.split(";", 1)[0]
        tail_parts = lbl.rsplit(".", 2)[-2:]
        lbl = f"{head}..{'.'.join(tail_parts)}"
    if len(lbl) > 48:
        lbl = f"{family}: {lbl[-(45 - len(family)) :]}" if len(family) < 18 else lbl[:45] + "..."
    return sanitize_text(lbl, max_len=50)


def pair_speedup_cases(
    keyed_rows: dict[tuple[str, str, str], dict[str, Any]],
    inventory_controls_by_key: dict[tuple[str, str, str], str],
    inventory_controls_by_case: dict[str, str],
) -> tuple[list[dict[str, Any]], int]:
    """Pair same-revision, same-(package, target) Frost vs Control cases deterministically.

    Selects the largest win (highest Control/Frost ratio) and largest loss (lowest
    Control/Frost ratio) per family among non-empty (N > 0) cases in ONE dataset.
    Never pairs across different targets or differing source revisions.
    Returns (selected_pairs, unmatched_frost_count).
    """
    all_pairs: list[dict[str, Any]] = []
    unmatched_frost = 0

    rows_by_group: dict[tuple[str, str], dict[str, dict[str, Any]]] = {}
    for (pkg, target, case_name), rec in keyed_rows.items():
        rows_by_group.setdefault((pkg, target), {})[case_name] = rec

    for key in sorted(keyed_rows.keys()):
        pkg, target, case_name = key
        fr = keyed_rows[key]
        if fr.get("role") == "control":
            continue
        group_rows = rows_by_group.get((pkg, target), {})
        ctrl_case = inventory_controls_by_key.get(key)
        if ctrl_case is None:
            ctrl_case = inventory_controls_by_case.get(case_name)
        if ctrl_case is None or ctrl_case not in group_rows:
            ctrl_case = _fallback_control_for_case(case_name, group_rows)
        if not ctrl_case or ctrl_case not in group_rows:
            unmatched_frost += 1
            continue
        ct = group_rows[ctrl_case]
        fr_rev = fr.get("source_revision", "")
        ct_rev = ct.get("source_revision", "")
        if fr_rev != ct_rev:
            unmatched_frost += 1
            continue
        if not fr_rev and fr.get("source_csv") != ct.get("source_csv"):
            unmatched_frost += 1
            continue
        if fr["median_ns"] <= 0.0 or ct["median_ns"] <= 0.0:
            unmatched_frost += 1
            continue
        all_pairs.append(
            {
                "label": _short_case_label(case_name, fr["family"]),
                "family": fr["family"],
                "size": fr.get("size"),
                "package": pkg,
                "target": target,
                "frost_case": case_name,
                "control_case": ctrl_case,
                "frost_ns": fr["median_ns"],
                "control_ns": ct["median_ns"],
                "ratio": ct["median_ns"] / fr["median_ns"],
            }
        )

    if not all_pairs:
        return [], unmatched_frost

    # Exclude trivial empty-container cases (n0 / empty) when non-empty cases exist.
    non_empty = [
        p
        for p in all_pairs
        if p["size"] != 0 and ".n0." not in p["frost_case"] and ".empty." not in p["frost_case"]
    ]
    pool = non_empty if non_empty else all_pairs

    by_family: dict[str, list[dict[str, Any]]] = {}
    for p in pool:
        by_family.setdefault(p["family"], []).append(p)

    selected_by_key: dict[tuple[str, str, str], dict[str, Any]] = {}
    for fam in sorted(by_family.keys()):
        fam_items = sorted(
            by_family[fam], key=lambda x: (x["ratio"], x["package"], x["target"], x["frost_case"])
        )
        worst = fam_items[0]
        best = fam_items[-1]
        selected_by_key[(best["package"], best["target"], best["frost_case"])] = best
        selected_by_key[(worst["package"], worst["target"], worst["frost_case"])] = worst

    selected = sorted(
        selected_by_key.values(),
        key=lambda x: (-x["ratio"], x["package"], x["target"], x["frost_case"]),
    )
    return selected, unmatched_frost


def _svg_header(width: int, height: int, title: str) -> list[str]:
    return [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{esc(title)}">',
        f"  <title>{esc(title)}</title>",
        "  <style>",
        "    text { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; fill: #0f172a; }",
        "    .title { font-size: 16px; font-weight: 700; }",
        "    .subtitle { font-size: 11px; fill: #475569; }",
        "    .provenance { font-size: 10px; fill: #64748b; }",
        "    .panel-title { font-size: 13px; font-weight: 600; fill: #1e293b; }",
        "    .axis-label { font-size: 11px; fill: #334155; font-weight: 600; }",
        "    .tick { font-size: 10px; fill: #475569; }",
        "    .legend { font-size: 10.5px; fill: #1e293b; }",
        "    .val { font-size: 10px; font-weight: 600; }",
        "    .grid { stroke: #e2e8f0; stroke-width: 1; }",
        "    .axis { stroke: #64748b; stroke-width: 1.2; }",
        "  </style>",
        f'  <rect x="0" y="0" width="{width}" height="{height}" fill="#ffffff" rx="6" />',
        f'  <rect x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" fill="none" stroke="#cbd5e1" rx="6" />',
    ]


def _append_provenance_footer(out: list[str], height: int, provenance: dict[str, str]) -> None:
    out.append(f'  <text x="24" y="{height - 10}" class="provenance">{esc(provenance["footer"])}</text>')


def render_scaling_curves_svg(
    rows: dict[str, dict[str, Any]],
    provenance: dict[str, str],
) -> str:
    """Render scaling-curves.svg from ONE dataset (log-X sizes, within-run min-max, n=7)."""
    width, height = 1040, 488
    frost_pts, std_pts = extract_normal_scaling_series(rows)

    out = _svg_header(width, height, "Frost Multi-Size Lookup Scaling Curves (ns/op)")
    out.append(
        '  <text x="24" y="30" class="title">Multi-Size 50%-Hit Lookup Scaling (ns/op, Log-X N)</text>'
    )
    out.append(
        '  <text x="24" y="48" class="subtitle">Solid: Frost median with shaded band &amp; whiskers (within-run min&#x2013;max, n=7). Dashed: same-revision std::collections control.</text>'
    )

    has_normal = any(frost_pts.get(f) for f, _, _ in NORMAL_FAMILIES_ORDERED + NORMAL_FAMILIES_HASHED)
    if not has_normal:
        generic: dict[str, list[dict[str, float]]] = {}
        for name in sorted(rows.keys()):
            r = rows[name]
            sz = r.get("size")
            if isinstance(sz, int) and sz > 0:
                key = f"{r['family']}.{r['role']}"
                generic.setdefault(key, []).append(
                    {
                        "n": float(sz),
                        "median": r["median_ns"],
                        "min": r["min_ns"],
                        "max": r["max_ns"],
                    }
                )
        for pts in generic.values():
            pts.sort(key=lambda p: p["n"])
        if not generic:
            out.append(
                '  <text x="520" y="240" text-anchor="middle" class="panel-title">No multi-size benchmark series found in active dataset.</text>'
            )
            _append_provenance_footer(out, height, provenance)
            out.append("</svg>\n")
            return "\n".join(out)
        _draw_scaling_panel(
            out,
            x0=72,
            y0=78,
            pw=920,
            ph=300,
            title="Sized Benchmark Series (ns, within-run min-max, n=7)",
            series=[
                (k, k, PALETTE[i % len(PALETTE)], pts, False)
                for i, (k, pts) in enumerate(sorted(generic.items()))
            ],
        )
        _append_provenance_footer(out, height, provenance)
        out.append("</svg>\n")
        return "\n".join(out)

    ordered_series: list[tuple[str, str, str, list[dict[str, float]], bool]] = []
    for fam, label, color in NORMAL_FAMILIES_ORDERED:
        if fam in frost_pts:
            ordered_series.append((fam, label, color, frost_pts[fam], False))
    if "ordered_map" in std_pts:
        ordered_series.append(("std_btree", "std::BTreeMap (ref)", "#475569", std_pts["ordered_map"], True))

    hashed_series: list[tuple[str, str, str, list[dict[str, float]], bool]] = []
    for fam, label, color in NORMAL_FAMILIES_HASHED:
        if fam in frost_pts:
            hashed_series.append((fam, label, color, frost_pts[fam], False))
    if "hash_map" in std_pts:
        hashed_series.append(("std_hashmap", "std::HashMap (ref)", "#475569", std_pts["hash_map"], True))

    _draw_scaling_panel(
        out,
        x0=66,
        y0=80,
        pw=430,
        ph=270,
        title="Ordered Contiguous Families vs BTreeMap",
        series=ordered_series,
    )
    _draw_scaling_panel(
        out,
        x0=572,
        y0=80,
        pw=430,
        ph=270,
        title="Hashed Families vs HashMap",
        series=hashed_series,
    )

    out.append(
        '  <text x="24" y="454" class="subtitle">Note: Normal single-direction lookups divide batch median by 256; FrozenBimap divides 512-query batch by 512. Error bands show within-run min&#x2013;max, n=7.</text>'
    )
    _append_provenance_footer(out, height, provenance)
    out.append("</svg>\n")
    return "\n".join(out)


def _draw_scaling_panel(
    out: list[str],
    x0: int,
    y0: int,
    pw: int,
    ph: int,
    title: str,
    series: list[tuple[str, str, str, list[dict[str, float]], bool]],
) -> None:
    out.append(f'  <text x="{x0}" y="{y0 - 12}" class="panel-title">{esc(title)}</text>')
    out.append(f'  <rect x="{x0}" y="{y0}" width="{pw}" height="{ph}" fill="#f8fafc" stroke="#e2e8f0" />')
    all_pts = [p for _, _, _, pts, _ in series for p in pts]
    if not all_pts:
        out.append(
            f'  <text x="{x0 + pw / 2:.1f}" y="{y0 + ph / 2:.1f}" text-anchor="middle" class="subtitle">No data points</text>'
        )
        return

    min_n = min(p["n"] for p in all_pts)
    max_n = max(p["n"] for p in all_pts)
    log_min = math.log10(max(min_n, 1.0))
    log_max = math.log10(max(max_n, min_n * 2.0))
    if log_max <= log_min:
        log_max = log_min + 1.0

    y_max_raw = max(p["max"] for p in all_pts)
    y_max = max(y_max_raw * 1.12, 1.0)
    step_base = 10.0 ** math.floor(math.log10(y_max / 4.0)) if y_max > 0 else 1.0
    nice_step = step_base
    for mult in (1.0, 2.0, 2.5, 5.0, 10.0):
        if y_max / (step_base * mult) <= 5.5:
            nice_step = step_base * mult
            break
    y_top = math.ceil(y_max / nice_step) * nice_step

    def sx(n_val: float) -> float:
        return x0 + 16.0 + ((math.log10(max(n_val, 1.0)) - log_min) / (log_max - log_min)) * (pw - 32.0)

    def sy(y_val: float) -> float:
        clamped = max(0.0, min(y_top, y_val))
        return y0 + ph - (clamped / y_top) * ph

    tick_val = 0.0
    while tick_val <= y_top + 1e-9:
        yy = sy(tick_val)
        out.append(f'  <line x1="{x0}" y1="{yy:.1f}" x2="{x0 + pw}" y2="{yy:.1f}" class="grid" />')
        label = f"{tick_val:.0f}" if nice_step >= 1.0 else f"{tick_val:.1f}"
        out.append(f'  <text x="{x0 - 8}" y="{yy + 3.5:.1f}" text-anchor="end" class="tick">{label}</text>')
        tick_val += nice_step

    unique_ns = sorted({int(round(p["n"])) for p in all_pts})
    chosen_ticks: list[int] = []
    last_x = -999.0
    for n_int in unique_ns:
        xx = sx(float(n_int))
        out.append(f'  <line x1="{xx:.1f}" y1="{y0}" x2="{xx:.1f}" y2="{y0 + ph}" class="grid" />')
        if xx - last_x >= 38.0 or n_int == unique_ns[-1]:
            chosen_ticks.append(n_int)
            last_x = xx
    for n_int in chosen_ticks:
        xx = sx(float(n_int))
        lbl = f"{n_int // 1000}k" if n_int >= 10000 and n_int % 1000 == 0 else str(n_int)
        out.append(f'  <text x="{xx:.1f}" y="{y0 + ph + 15}" text-anchor="middle" class="tick">{lbl}</text>')

    out.append(f'  <line x1="{x0}" y1="{y0 + ph}" x2="{x0 + pw}" y2="{y0 + ph}" class="axis" />')
    out.append(f'  <line x1="{x0}" y1="{y0}" x2="{x0}" y2="{y0 + ph}" class="axis" />')
    out.append(
        f'  <text x="{x0 + pw / 2:.1f}" y="{y0 + ph + 32}" text-anchor="middle" class="axis-label">Logical Size N (log scale)</text>'
    )
    out.append(
        f'  <text x="{x0 - 46}" y="{y0 + ph / 2:.1f}" text-anchor="middle" class="axis-label" transform="rotate(-90 {x0 - 46} {y0 + ph / 2:.1f})">ns / op</text>'
    )

    for _, _, color, pts, is_dashed in series:
        if is_dashed or len(pts) < 2:
            continue
        upper = [f"{sx(p['n']):.1f},{sy(p['max']):.1f}" for p in pts]
        lower = [f"{sx(p['n']):.1f},{sy(p['min']):.1f}" for p in reversed(pts)]
        poly = " ".join(upper + lower)
        out.append(f'  <polygon points="{poly}" fill="{color}" fill-opacity="0.12" />')

    for _, _, color, pts, is_dashed in series:
        if len(pts) >= 2:
            line_pts = " ".join(f"{sx(p['n']):.1f},{sy(p['median']):.1f}" for p in pts)
            dash_attr = ' stroke-dasharray="5,4"' if is_dashed else ""
            sw = "1.8" if is_dashed else "2.2"
            out.append(
                f'  <polyline fill="none" stroke="{color}" stroke-width="{sw}"{dash_attr} points="{line_pts}" />'
            )
        for p in pts:
            xx = sx(p["n"])
            ym = sy(p["median"])
            ylo = sy(p["min"])
            yhi = sy(p["max"])
            if not is_dashed:
                out.append(
                    f'  <line x1="{xx:.1f}" y1="{yhi:.1f}" x2="{xx:.1f}" y2="{ylo:.1f}" stroke="{color}" stroke-width="1.1" stroke-opacity="0.7" />'
                )
                out.append(
                    f'  <line x1="{xx - 3:.1f}" y1="{yhi:.1f}" x2="{xx + 3:.1f}" y2="{yhi:.1f}" stroke="{color}" stroke-width="1.1" />'
                )
                out.append(
                    f'  <line x1="{xx - 3:.1f}" y1="{ylo:.1f}" x2="{xx + 3:.1f}" y2="{ylo:.1f}" stroke="{color}" stroke-width="1.1" />'
                )
                out.append(
                    f'  <circle cx="{xx:.1f}" cy="{ym:.1f}" r="3.2" fill="{color}" stroke="#ffffff" stroke-width="1" />'
                )
            else:
                out.append(
                    f'  <rect x="{xx - 2.8:.1f}" y="{ym - 2.8:.1f}" width="5.6" height="5.6" fill="#ffffff" stroke="{color}" stroke-width="1.5" />'
                )

    leg_y0 = y0 + ph + 48
    for idx, (_, label, color, _, is_dashed) in enumerate(series):
        col = idx % 2
        row = idx // 2
        lx = x0 + col * 215
        ly = leg_y0 + row * 18
        dash_attr = ' stroke-dasharray="4,3"' if is_dashed else ""
        out.append(
            f'  <line x1="{lx}" y1="{ly - 3}" x2="{lx + 18}" y2="{ly - 3}" stroke="{color}" stroke-width="2.2"{dash_attr} />'
        )
        out.append(f'  <text x="{lx + 24}" y="{ly}" class="legend">{esc(label)}</text>')


def render_speedup_ratios_svg(
    keyed_rows: dict[tuple[str, str, str], dict[str, Any]],
    inventory_controls_by_key: dict[tuple[str, str, str], str],
    inventory_controls_by_case: dict[str, str],
    provenance: dict[str, str],
    dataset_label: str,
) -> str:
    """Render same-revision symmetric log-ratio speedup chart (Control / Frost).

    Selects the highest and lowest Control/Frost ratio per family (N > 0) strictly
    within ONE dataset and matching (package, target, source_revision). Never mixes
    baseline and candidate rows; REVERT rows are rendered exclusively in opt-deltas.svg.
    """
    pairs, unmatched_count = pair_speedup_cases(
        keyed_rows, inventory_controls_by_key, inventory_controls_by_case
    )

    row_h = 24
    top_pad = 92
    bot_pad = 80
    height = max(250, top_pad + len(pairs) * row_h + bot_pad)
    width = 1000
    label_w = 305
    chart_x0 = label_w + 16
    chart_w = 550
    val_x = chart_x0 + chart_w + 14

    out = _svg_header(width, height, "Symmetric Log-Ratio Speedup Chart (Control / Frost)")
    out.append(
        f'  <text x="24" y="30" class="title">Same-Revision Control / Frost Ratio ({esc(dataset_label)}, 1.0x Parity Centerline)</text>'
    )
    out.append(
        '  <text x="24" y="48" class="subtitle">Rule: highest and lowest Control/Frost ratio per family (N &gt; 0, same revision only). Right (&gt;1x): Frost faster; left (&lt;1x): Control faster.</text>'
    )
    if unmatched_count > 0:
        out.append(
            f'  <text x="24" y="64" class="subtitle">Note: {unmatched_count} Frost case(s) without a same-revision control were omitted (never paired across revisions).</text>'
        )

    if not pairs:
        out.append(
            '  <text x="500" y="150" text-anchor="middle" class="panel-title">No same-revision Frost-vs-Control pairs found in active dataset.</text>'
        )
        _append_provenance_footer(out, height, provenance)
        out.append("</svg>\n")
        return "\n".join(out)

    max_abs_log = max(abs(math.log2(max(it["ratio"], 1e-6))) for it in pairs)
    domain_exp = min(4.0, max(2.0, math.ceil(max_abs_log)))

    def rx(ratio: float) -> tuple[float, bool]:
        lg = math.log2(max(ratio, 1e-6))
        clamped = False
        if lg > domain_exp:
            lg = domain_exp
            clamped = True
        elif lg < -domain_exp:
            lg = -domain_exp
            clamped = True
        pos = chart_x0 + ((lg + domain_exp) / (2.0 * domain_exp)) * chart_w
        return pos, clamped

    center_x = chart_x0 + chart_w / 2.0
    chart_h = len(pairs) * row_h

    out.append(
        f'  <rect x="{chart_x0}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#fff7ed" />'
    )
    out.append(
        f'  <rect x="{center_x:.1f}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#f0fdfa" />'
    )

    exp_int = int(domain_exp)
    for e in range(-exp_int, exp_int + 1):
        val = 2.0**e
        xx, _ = rx(val)
        cls = "axis" if e == 0 else "grid"
        out.append(
            f'  <line x1="{xx:.1f}" y1="{top_pad - 6}" x2="{xx:.1f}" y2="{top_pad + chart_h + 6}" class="{cls}" />'
        )
        lbl = f"1/{int(2 ** (-e))}x" if e < 0 else (f"{int(val)}x" if e > 0 else "1.0x")
        out.append(f'  <text x="{xx:.1f}" y="{top_pad - 12}" text-anchor="middle" class="tick">{lbl}</text>')
        out.append(
            f'  <text x="{xx:.1f}" y="{top_pad + chart_h + 22}" text-anchor="middle" class="tick">{lbl}</text>'
        )

    out.append(
        f'  <text x="{chart_x0 + 8}" y="{top_pad + chart_h + 42}" class="subtitle">&lt;&#x2014; Control faster (&lt; 1.0x)</text>'
    )
    out.append(
        f'  <text x="{chart_x0 + chart_w - 8}" y="{top_pad + chart_h + 42}" text-anchor="end" class="subtitle">Frost faster (&gt; 1.0x) &#x2014;&gt;</text>'
    )

    for idx, item in enumerate(pairs):
        cy = top_pad + idx * row_h + row_h / 2.0
        ratio = item["ratio"]
        tx, clamped = rx(ratio)
        is_win = ratio >= 1.0

        out.append(
            f'  <text x="{label_w}" y="{cy + 3.5:.1f}" text-anchor="end" class="tick">{esc(item["label"])}</text>'
        )
        bx = min(center_x, tx)
        bw = max(abs(tx - center_x), 2.0)
        if is_win:
            out.append(
                f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#0d9488" rx="2" />'
            )
            val_color = "#0f766e"
        else:
            out.append(
                f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#d97706" rx="2" />'
            )
            val_color = "#b45309"
        badge = f"{format_ratio(ratio)}" + (" (capped)" if clamped else "")
        out.append(
            f'  <text x="{val_x}" y="{cy + 3.5:.1f}" class="val" style="fill:{val_color}">{esc(badge)}</text>'
        )

    _append_provenance_footer(out, height, provenance)
    out.append("</svg>\n")
    return "\n".join(out)


def render_alloc_scaling_svg(
    alloc_rows: list[dict[str, Any]],
    provenance: dict[str, str],
) -> str:
    """Render allocation-count and bytes-allocated scaling bars from stats_alloc."""
    width = 980
    if not alloc_rows:
        height = 258
        out = _svg_header(width, height, "Allocation Count and Bytes Allocated (stats_alloc)")
        out.append(
            '  <text x="24" y="32" class="title">Allocation Count &amp; Bytes Allocated (stats_alloc)</text>'
        )
        out.append(
            '  <text x="24" y="52" class="subtitle">Deterministic heap accounting from allocation_accounting and exotic_alloc_accounting harnesses.</text>'
        )
        out.append(
            '  <rect x="24" y="76" width="932" height="128" fill="#f8fafc" stroke="#cbd5e1" stroke-dasharray="4,3" rx="6" />'
        )
        out.append(
            '  <text x="490" y="128" text-anchor="middle" class="panel-title">No allocation baseline input supplied (--alloc-input omitted)</text>'
        )
        out.append(
            '  <text x="490" y="152" text-anchor="middle" class="subtitle">Generate with: make bench-viz BENCH_VIZ_ALLOC=path/to/alloc-baseline.json</text>'
        )
        out.append(
            '  <text x="490" y="172" text-anchor="middle" class="subtitle">Accepts CSV or JSON output emitted by allocation_accounting --json and exotic_alloc_accounting --json.</text>'
        )
        _append_provenance_footer(out, height, provenance)
        out.append("</svg>\n")
        return "\n".join(out)

    sorted_rows = sorted(alloc_rows, key=lambda r: (-r["bytes"], -r["allocs"], r["case"]))
    display = sorted_rows[:28]

    row_h = 24
    top_pad = 86
    bot_pad = 58
    height = max(258, top_pad + len(display) * row_h + bot_pad)

    out = _svg_header(width, height, "Allocation Count and Bytes Allocated (stats_alloc)")
    out.append(
        '  <text x="24" y="30" class="title">Allocation Count &amp; Bytes Allocated (stats_alloc)</text>'
    )
    out.append(
        f'  <text x="24" y="48" class="subtitle">Showing {len(display)} of {len(sorted_rows)} measured cases sorted by bytes allocated (deterministic single-threaded System allocator).</text>'
    )

    label_w = 290
    p1_x = label_w + 16
    p1_w = 240
    p2_x = p1_x + p1_w + 95
    p2_w = 240

    out.append(f'  <text x="{p1_x}" y="72" class="panel-title">Heap Allocations (count)</text>')
    out.append(f'  <text x="{p2_x}" y="72" class="panel-title">Bytes Allocated</text>')

    max_allocs = max((r["allocs"] for r in display), default=1) or 1
    max_bytes = max((r["bytes"] for r in display), default=1) or 1

    for idx, r in enumerate(display):
        cy = top_pad + idx * row_h + row_h / 2.0
        out.append(
            f'  <text x="{label_w}" y="{cy + 3.5:.1f}" text-anchor="end" class="tick">{esc(r["case"][:44])}</text>'
        )
        aw = (r["allocs"] / max_allocs) * p1_w if r["allocs"] > 0 else 2.0
        acolor = "#0d9488" if r["allocs"] == 0 else "#2563eb"
        out.append(
            f'  <rect x="{p1_x}" y="{cy - 6:.1f}" width="{aw:.1f}" height="12" fill="{acolor}" rx="2" />'
        )
        albl = f"{r['allocs']}" + (f" (+{r['reallocs']}r)" if r["reallocs"] > 0 else "")
        out.append(
            f'  <text x="{p1_x + aw + 6:.1f}" y="{cy + 3.5:.1f}" class="val">{esc(albl)}</text>'
        )
        bw = (r["bytes"] / max_bytes) * p2_w if r["bytes"] > 0 else 2.0
        bcolor = "#0d9488" if r["bytes"] == 0 else "#7c3aed"
        out.append(
            f'  <rect x="{p2_x}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="{bcolor}" rx="2" />'
        )
        out.append(
            f'  <text x="{p2_x + bw + 6:.1f}" y="{cy + 3.5:.1f}" class="val">{esc(format_bytes(float(r["bytes"])))}</text>'
        )

    _append_provenance_footer(out, height, provenance)
    out.append("</svg>\n")
    return "\n".join(out)


def render_opt_deltas_svg(
    baseline_keyed: dict[tuple[str, str, str], dict[str, Any]],
    baseline_rows: dict[str, dict[str, Any]],
    candidate_rows: dict[str, dict[str, Any]],
    results_rows: list[dict[str, Any]],
    inventory_controls_by_key: dict[tuple[str, str, str], str],
    inventory_controls: dict[str, str],
    provenance: dict[str, str],
) -> str:
    """Render before-vs-after optimization deltas from results TSV and/or candidate CSVs.

    REVERT rows appear strictly here (not in speedup-ratios.svg). Untimed rows render
    as `not timed` instead of `1.00x`.
    """
    items: list[dict[str, Any]] = []
    mode_subtitle = ""

    if results_rows:
        mode_subtitle = "Paired BAAB optimization ledger (KEEP solid, REVERT hollow dashed, untimed labeled explicitly; symmetric log2 ratio)."
        for r in results_rows:
            items.append(
                {
                    "label": sanitize_text(f"{r['hyp_id']}: {r['primary_case']}", 54),
                    "ratio": r["speedup_ratio"],
                    "untimed": bool(r["untimed"]),
                    "decision": r["decision"],
                }
            )
    elif candidate_rows:
        mode_subtitle = "Before-vs-after matched case comparison (baseline / candidate median; > 1.0x faster, < 1.0x slower)."
        matched: list[dict[str, Any]] = []
        for case_name in sorted(set(baseline_rows.keys()) & set(candidate_rows.keys())):
            b = baseline_rows[case_name]["median_ns"]
            c = candidate_rows[case_name]["median_ns"]
            if b > 0.0 and c > 0.0:
                matched.append(
                    {
                        "label": sanitize_text(case_name, 54),
                        "ratio": b / c,
                        "untimed": False,
                        "decision": "CANDIDATE",
                    }
                )
        matched.sort(key=lambda x: (-abs(math.log2(max(x["ratio"], 1e-6))), x["label"]))
        top_movers = matched[:24]
        top_movers.sort(key=lambda x: (-x["ratio"], x["label"]))
        items = top_movers
    else:
        mode_subtitle = "Baseline-only mode: current Control/Frost < 1.0x optimization targets."
        pairs, _ = pair_speedup_cases(
            baseline_keyed, inventory_controls_by_key, inventory_controls
        )
        losses = [p for p in pairs if p["ratio"] < 1.0]
        losses.sort(key=lambda p: (p["ratio"], p["label"]))
        for p in losses[:18]:
            items.append(
                {
                    "label": sanitize_text(p["label"], 54),
                    "ratio": p["ratio"],
                    "untimed": False,
                    "decision": "BASELINE",
                }
            )

    row_h = 25
    top_pad = 86
    bot_pad = 80
    height = max(258, top_pad + len(items) * row_h + bot_pad)
    width = 1000
    label_w = 305
    chart_x0 = label_w + 16
    chart_w = 470
    val_x = chart_x0 + chart_w + 14

    out = _svg_header(width, height, "Optimization Before-vs-After Deltas")
    out.append('  <text x="24" y="30" class="title">Optimization Deltas (Before / After Ratio)</text>')
    out.append(f'  <text x="24" y="48" class="subtitle">{esc(mode_subtitle)}</text>')

    if not items:
        out.append(
            '  <text x="500" y="150" text-anchor="middle" class="panel-title">No candidate delta rows or baseline gaps to plot.</text>'
        )
        _append_provenance_footer(out, height, provenance)
        out.append("</svg>\n")
        return "\n".join(out)

    timed_ratios = [it["ratio"] for it in items if not it["untimed"] and it["ratio"] is not None]
    max_abs_log = max((abs(math.log2(max(r, 1e-6))) for r in timed_ratios), default=1.0)
    domain_exp = min(4.0, max(1.0, math.ceil(max_abs_log)))

    def rx(ratio: float) -> float:
        lg = max(-domain_exp, min(domain_exp, math.log2(max(ratio, 1e-6))))
        return chart_x0 + ((lg + domain_exp) / (2.0 * domain_exp)) * chart_w

    center_x = chart_x0 + chart_w / 2.0
    chart_h = len(items) * row_h
    out.append(
        f'  <rect x="{chart_x0}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#fff7ed" />'
    )
    out.append(
        f'  <rect x="{center_x:.1f}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#f0fdfa" />'
    )

    exp_int = int(domain_exp)
    for e in range(-exp_int, exp_int + 1):
        val = 2.0**e
        xx = rx(val)
        cls = "axis" if e == 0 else "grid"
        out.append(
            f'  <line x1="{xx:.1f}" y1="{top_pad - 6}" x2="{xx:.1f}" y2="{top_pad + chart_h + 6}" class="{cls}" />'
        )
        lbl = f"1/{int(2 ** (-e))}x" if e < 0 else (f"{int(val)}x" if e > 0 else "1.0x")
        out.append(f'  <text x="{xx:.1f}" y="{top_pad - 12}" text-anchor="middle" class="tick">{lbl}</text>')
        out.append(
            f'  <text x="{xx:.1f}" y="{top_pad + chart_h + 22}" text-anchor="middle" class="tick">{lbl}</text>'
        )

    for idx, it in enumerate(items):
        cy = top_pad + idx * row_h + row_h / 2.0
        dec = it["decision"]
        out.append(
            f'  <text x="{label_w}" y="{cy + 3.5:.1f}" text-anchor="end" class="tick">{esc(it["label"])}</text>'
        )
        if it["untimed"] or it["ratio"] is None:
            out.append(
                f'  <rect x="{center_x - 5.0:.1f}" y="{cy - 5:.1f}" width="10.0" height="10" fill="#f1f5f9" stroke="#64748b" stroke-width="1.2" stroke-dasharray="2,2" rx="2" />'
            )
            badge = f"not timed [{dec}]"
            col = "#475569"
        else:
            ratio = float(it["ratio"])
            tx = rx(ratio)
            bx = min(center_x, tx)
            bw = max(abs(tx - center_x), 2.0)
            if dec == "REVERT":
                out.append(
                    f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#fee2e2" stroke="#b91c1c" stroke-width="1.4" stroke-dasharray="3,2" rx="2" />'
                )
                col = "#b91c1c"
            elif dec == "BASELINE":
                out.append(
                    f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#f59e0b" rx="2" />'
                )
                col = "#b45309"
            elif ratio >= 1.0:
                out.append(
                    f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#0d9488" rx="2" />'
                )
                col = "#0f766e"
            else:
                out.append(
                    f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#dc2626" rx="2" />'
                )
                col = "#b91c1c"
            badge = f"{format_ratio(ratio)} [{dec}]"
        out.append(f'  <text x="{val_x}" y="{cy + 3.5:.1f}" class="val" style="fill:{col}">{esc(badge)}</text>')

    out.append(
        f'  <text x="{chart_x0 + 8}" y="{top_pad + chart_h + 42}" class="subtitle">&lt;&#x2014; Slower / Regression</text>'
    )
    out.append(
        f'  <text x="{chart_x0 + chart_w - 8}" y="{top_pad + chart_h + 42}" text-anchor="end" class="subtitle">Faster / Speedup &#x2014;&gt;</text>'
    )
    _append_provenance_footer(out, height, provenance)
    out.append("</svg>\n")
    return "\n".join(out)


def render_html_dashboard(
    baseline_keyed: dict[tuple[str, str, str], dict[str, Any]],
    candidate_keyed: dict[tuple[str, str, str], dict[str, Any]],
    alloc_rows: list[dict[str, Any]],
    results_rows: list[dict[str, Any]],
    profile_entries: list[dict[str, Any]],
    control_shifts: list[dict[str, Any]],
    control_shift_pct: float,
    provenance: dict[str, str],
    svgs: dict[str, str],
) -> str:
    """Render a 100% self-contained offline interactive HTML dashboard over the exact key union."""
    shift_by_case = {s["case"]: s["shift_pct"] for s in control_shifts}
    union_keys = sorted(set(baseline_keyed.keys()) | set(candidate_keyed.keys()))
    table_rows: list[dict[str, Any]] = []
    for key in union_keys:
        pkg, target, case_name = key
        base = baseline_keyed.get(key)
        cand = candidate_keyed.get(key)
        meta_src = cand if cand is not None else base
        assert meta_src is not None
        delta_ratio = (
            round(base["median_ns"] / cand["median_ns"], 4)
            if base is not None and cand is not None and base["median_ns"] > 0.0 and cand["median_ns"] > 0.0
            else None
        )
        table_rows.append(
            {
                "case": case_name,
                "package": pkg,
                "crate": pkg,
                "target": target,
                "family": meta_src["family"],
                "op": meta_src["op"],
                "size": meta_src["size"],
                "role": meta_src["role"],
                "hit_rate": meta_src["hit_rate"],
                "tier": meta_src["tier"],
                "tags": meta_src["tags"],
                "baseline_ns": round(base["median_ns"], 3) if base is not None else None,
                "candidate_ns": round(cand["median_ns"], 3) if cand is not None else None,
                "delta_ratio": delta_ratio,
                "control_shift_pct": shift_by_case.get(case_name),
            }
        )

    payload = {
        "provenance": {
            "short_sha": provenance["short_sha"],
            "source_dirty": provenance["source_dirty"],
            "rustc": provenance["rustc"],
            "cpu_model": provenance["cpu_model"],
        },
        "rows": table_rows,
        "allocs": alloc_rows,
        "results": [
            {
                "iter": r["iter"],
                "hyp_id": r["hyp_id"],
                "bead_id": r["bead_id"],
                "decision": r["decision"],
                "bench_target": r["bench_target"],
                "primary_case": r["primary_case"],
                "before_ns": r["before_ns"],
                "after_ns": r["after_ns"],
                "speedup_ratio": r["speedup_ratio"],
                "untimed": r["untimed"],
                "allocs_before_after": r["allocs_before_after"],
                "bytes_before_after": r["bytes_before_after"],
                "guardrail_case": r.get("guardrail_case"),
                "guardrail_delta_pct": r.get("guardrail_delta_pct"),
                "worst_guardrail_and_delta": r["worst_guardrail_and_delta"],
            }
            for r in results_rows
        ],
        "profiles": profile_entries,
        "control_shifts": control_shifts,
    }
    json_blob = safe_json_for_script(payload)

    keep_count = sum(1 for r in results_rows if r["decision"] in ("KEEP", "KEEP_ALLOC_UNVERIFIED"))
    revert_count = sum(1 for r in results_rows if r["decision"] == "REVERT")
    crates_count = len({r["package"] for r in table_rows})

    svg_blocks = []
    for key, heading in (
        ("scaling-curves.svg", "Multi-Size Scaling Curves"),
        ("speedup-ratios.svg", "Same-Revision Control / Frost Ratios"),
        ("opt-deltas.svg", "Optimization Deltas"),
        ("alloc-scaling.svg", "Allocation Accounting (stats_alloc)"),
    ):
        svg_blocks.append(
            f'<section class="card"><h2>{esc(heading)}</h2><div class="svg-wrap">{svgs[key]}</div></section>'
        )

    control_shift_html = ""
    if control_shifts:
        shift_rows_html = []
        for s in control_shifts[:50]:
            shift_rows_html.append(
                "<tr>"
                f"<td>{esc(s['case'])}</td>"
                f"<td class=\"num\">{s['baseline_ns']:.2f}</td>"
                f"<td class=\"num\">{s['candidate_ns']:.2f}</td>"
                f"<td class=\"num\">{s['factor']:.2f}x ({esc(s['direction'])})</td>"
                f"<td class=\"num\">{s['shift_pct']:.1f}%</td>"
                "</tr>"
            )
        control_shift_html = (
            '<section class="card warn-card" id="control-shift-section">'
            f"<h2>Control Shift Warnings ({len(control_shifts)} control case(s) moved &gt; {control_shift_pct:.1f}%)</h2>"
            '<p class="muted">Native control cases shifted materially between baseline and candidate archives; ratios derived against shifted controls require re-measurement.</p>'
            '<div class="table-wrap"><table>'
            "<thead><tr><th>Control Case</th><th class=\"num\">Baseline (ns)</th><th class=\"num\">Candidate (ns)</th><th class=\"num\">Factor</th><th class=\"num\">Shift</th></tr></thead>"
            f"<tbody>{''.join(shift_rows_html)}</tbody>"
            "</table></div></section>"
        )

    profile_html = ""
    if profile_entries:
        items_li = []
        for p in profile_entries:
            safe_href = validate_safe_local_href(p["local_href"])
            syms = "; ".join(p["top_symbols"]) if p["top_symbols"] else "summary available"
            items_li.append(
                f'<li><a href="{esc(safe_href)}">{esc(p["label"])}</a> '
                f'<span class="muted">({esc(syms)})</span></li>'
            )
        profile_html = (
            '<section class="card"><h2>Profiler Hotspot Summaries</h2>'
            f'<ul>{"".join(items_li)}</ul></section>'
        )

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Frost Offline Benchmark Dashboard</title>
<style>
  :root {{ --bg:#f8fafc; --fg:#0f172a; --muted:#475569; --card:#ffffff; --border:#cbd5e1; --accent:#0f766e; }}
  body {{ margin:0; font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif; background:var(--bg); color:var(--fg); line-height:1.45; }}
  header {{ background:#0f172a; color:#f8fafc; padding:18px 24px; }}
  header h1 {{ margin:0 0 4px 0; font-size:20px; }}
  header p {{ margin:0; color:#cbd5e1; font-size:13px; }}
  main {{ max-width:1280px; margin:20px auto; padding:0 16px 48px 16px; }}
  .kpis {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(170px,1fr)); gap:12px; margin-bottom:18px; }}
  .kpi {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:12px 14px; }}
  .kpi .num {{ font-size:22px; font-weight:700; color:var(--accent); }}
  .kpi .lbl {{ font-size:12px; color:var(--muted); }}
  .kpi.warn .num {{ color:#b45309; }}
  .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:16px; margin-bottom:18px; }}
  .warn-card {{ border-color:#f59e0b; background:#fffbeb; }}
  .card h2 {{ margin:0 0 12px 0; font-size:16px; }}
  .svg-wrap {{ overflow-x:auto; }}
  .svg-wrap svg {{ max-width:100%; height:auto; display:block; }}
  .filters {{ display:flex; flex-wrap:wrap; gap:8px; margin-bottom:12px; align-items:center; }}
  .filters input, .filters select {{ padding:6px 8px; border:1px solid var(--border); border-radius:4px; font-size:13px; background:#fff; color:var(--fg); }}
  .table-wrap {{ overflow-x:auto; max-height:520px; overflow-y:auto; border:1px solid var(--border); border-radius:6px; }}
  table {{ width:100%; border-collapse:collapse; font-size:12.5px; }}
  th, td {{ padding:6px 8px; border-bottom:1px solid #e2e8f0; text-align:left; white-space:nowrap; }}
  th {{ background:#f1f5f9; position:sticky; top:0; cursor:pointer; user-select:none; }}
  td.num, th.num {{ text-align:right; font-variant-numeric:tabular-nums; }}
  .muted {{ color:var(--muted); font-size:12px; }}
  .pill {{ display:inline-block; padding:1px 6px; border-radius:10px; font-size:11px; background:#e2e8f0; margin-right:3px; }}
  .keep {{ background:#ccfbf1; color:#0f766e; font-weight:600; }}
  .revert {{ background:#fee2e2; color:#b91c1c; font-weight:600; }}
  .shift {{ background:#fef3c7; color:#92400e; font-weight:600; }}
</style>
</head>
<body>
<header>
  <h1>Frost Offline Benchmark Dashboard</h1>
  <p>Self-contained offline report ({esc(provenance["footer"])}).</p>
</header>
<main>
  <div class="kpis">
    <div class="kpi"><div class="num">{len(table_rows)}</div><div class="lbl">Timed Cases (Union)</div></div>
    <div class="kpi"><div class="num">{crates_count}</div><div class="lbl">Packages</div></div>
    <div class="kpi"><div class="num">{len(alloc_rows)}</div><div class="lbl">Allocation Baselines</div></div>
    <div class="kpi"><div class="num">{keep_count} / {revert_count}</div><div class="lbl">Ledger KEEP / REVERT</div></div>
    <div class="kpi{' warn' if control_shifts else ''}"><div class="num">{len(control_shifts)}</div><div class="lbl">Control Shifts (&gt;{control_shift_pct:.0f}%)</div></div>
  </div>
  {control_shift_html}
  {"".join(svg_blocks)}
  {profile_html}
  <section class="card">
    <h2>Interactive Case Explorer (Baseline &#x222A; Candidate)</h2>
    <div class="filters">
      <input id="f-search" type="search" placeholder="Filter case substring..." aria-label="Filter case substring">
      <select id="f-crate" aria-label="Filter package"><option value="">All packages</option></select>
      <select id="f-family" aria-label="Filter family"><option value="">All families</option></select>
      <select id="f-op" aria-label="Filter operation"><option value="">All ops</option></select>
      <select id="f-size" aria-label="Filter size"><option value="">All sizes</option></select>
      <select id="f-role" aria-label="Filter role"><option value="">All roles</option></select>
      <select id="f-tag" aria-label="Filter tag"><option value="">All tags</option></select>
      <span id="f-count" class="muted"></span>
    </div>
    <div class="table-wrap">
      <table>
        <thead>
          <tr>
            <th data-col="case">Case</th>
            <th data-col="package">Package</th>
            <th data-col="target">Target</th>
            <th data-col="family">Family</th>
            <th data-col="op">Op</th>
            <th data-col="size" class="num">N</th>
            <th data-col="role">Role</th>
            <th data-col="baseline_ns" class="num">Baseline (ns)</th>
            <th data-col="candidate_ns" class="num">Candidate (ns)</th>
            <th data-col="delta_ratio" class="num">Delta (B/C)</th>
            <th>Tags</th>
          </tr>
        </thead>
        <tbody id="case-tbody"></tbody>
      </table>
    </div>
  </section>
  <section class="card" id="ledger-section" style="display:none">
    <h2>Optimization Ledger (KEEP &amp; REVERT)</h2>
    <div class="table-wrap">
      <table>
        <thead><tr><th>Iter</th><th>Hyp</th><th>Bead</th><th>Decision</th><th>Primary Case</th><th class="num">Before (ns)</th><th class="num">After (ns)</th><th class="num">Ratio</th><th>Allocs</th><th>Guardrail</th></tr></thead>
        <tbody id="ledger-tbody"></tbody>
      </table>
    </div>
  </section>
</main>
<script>
(function() {{
  const DATA = {json_blob};
  const rows = DATA.rows || [];
  let sortCol = "case";
  let sortAsc = true;

  function escHtml(s) {{
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }}

  function fmtNum(v) {{
    return v != null ? Number(v).toFixed(2) : "\\u2014";
  }}

  function populateSelect(id, values) {{
    const sel = document.getElementById(id);
    values.forEach(function(v) {{
      const opt = document.createElement("option");
      opt.value = String(v);
      opt.textContent = String(v);
      sel.appendChild(opt);
    }});
  }}

  const uniq = function(arr) {{ return Array.from(new Set(arr.filter(function(x) {{ return x !== null && x !== ""; }}))).sort(); }};
  populateSelect("f-crate", uniq(rows.map(function(r) {{ return r.package; }})));
  populateSelect("f-family", uniq(rows.map(function(r) {{ return r.family; }})));
  populateSelect("f-op", uniq(rows.map(function(r) {{ return r.op; }})));
  populateSelect("f-size", uniq(rows.map(function(r) {{ return r.size; }})).sort(function(a, b) {{ return Number(a) - Number(b); }}));
  populateSelect("f-role", uniq(rows.map(function(r) {{ return r.role; }})));
  populateSelect("f-tag", uniq(rows.reduce(function(acc, r) {{ return acc.concat(r.tags || []); }}, [])));

  function renderTable() {{
    const q = (document.getElementById("f-search").value || "").toLowerCase();
    const fc = document.getElementById("f-crate").value;
    const ff = document.getElementById("f-family").value;
    const fo = document.getElementById("f-op").value;
    const fs = document.getElementById("f-size").value;
    const fr = document.getElementById("f-role").value;
    const ft = document.getElementById("f-tag").value;

    const filtered = rows.filter(function(r) {{
      if (q && r.case.toLowerCase().indexOf(q) === -1) return false;
      if (fc && r.package !== fc) return false;
      if (ff && r.family !== ff) return false;
      if (fo && r.op !== fo) return false;
      if (fs && String(r.size) !== fs) return false;
      if (fr && r.role !== fr) return false;
      if (ft && (r.tags || []).indexOf(ft) === -1) return false;
      return true;
    }});

    filtered.sort(function(a, b) {{
      const va = a[sortCol];
      const vb = b[sortCol];
      if (va == null && vb == null) return 0;
      if (va == null) return 1;
      if (vb == null) return -1;
      if (typeof va === "number" && typeof vb === "number") return sortAsc ? va - vb : vb - va;
      return sortAsc ? String(va).localeCompare(String(vb)) : String(vb).localeCompare(String(va));
    }});

    document.getElementById("f-count").textContent = filtered.length + " / " + rows.length + " cases";
    const tbody = document.getElementById("case-tbody");
    const limit = Math.min(filtered.length, 500);
    let htmlStr = "";
    for (let i = 0; i < limit; i++) {{
      const r = filtered[i];
      let pills = (r.tags || []).map(function(t) {{ return '<span class="pill">' + escHtml(t) + '</span>'; }}).join("");
      if (r.control_shift_pct != null) {{
        pills += '<span class="pill shift">shift ' + Number(r.control_shift_pct).toFixed(1) + '%</span>';
      }}
      const delta = r.delta_ratio != null ? r.delta_ratio.toFixed(2) + "x" : "\\u2014";
      htmlStr += "<tr>"
        + "<td>" + escHtml(r.case) + "</td>"
        + "<td>" + escHtml(r.package) + "</td>"
        + "<td>" + escHtml(r.target) + "</td>"
        + "<td>" + escHtml(r.family) + "</td>"
        + "<td>" + escHtml(r.op) + "</td>"
        + '<td class="num">' + (r.size != null ? escHtml(r.size) : "\\u2014") + "</td>"
        + "<td>" + escHtml(r.role) + "</td>"
        + '<td class="num">' + fmtNum(r.baseline_ns) + "</td>"
        + '<td class="num">' + fmtNum(r.candidate_ns) + "</td>"
        + '<td class="num">' + escHtml(delta) + "</td>"
        + "<td>" + pills + "</td>"
        + "</tr>";
    }}
    tbody.innerHTML = htmlStr;
  }}

  ["f-search", "f-crate", "f-family", "f-op", "f-size", "f-role", "f-tag"].forEach(function(id) {{
    document.getElementById(id).addEventListener("input", renderTable);
    document.getElementById(id).addEventListener("change", renderTable);
  }});
  document.querySelectorAll("th[data-col]").forEach(function(th) {{
    th.addEventListener("click", function() {{
      const col = th.getAttribute("data-col");
      if (sortCol === col) {{ sortAsc = !sortAsc; }} else {{ sortCol = col; sortAsc = true; }}
      renderTable();
    }});
  }});

  if ((DATA.results || []).length > 0) {{
    document.getElementById("ledger-section").style.display = "block";
    let lhtml = "";
    DATA.results.forEach(function(r) {{
      const cls = (r.decision === "KEEP" || r.decision === "KEEP_ALLOC_UNVERIFIED") ? "keep" : (r.decision === "REVERT" ? "revert" : "");
      const ratioTxt = (r.untimed || r.speedup_ratio == null) ? "not timed" : (Number(r.speedup_ratio).toFixed(3) + "x");
      lhtml += "<tr>"
        + "<td>" + escHtml(r.iter) + "</td>"
        + "<td>" + escHtml(r.hyp_id) + "</td>"
        + "<td>" + escHtml(r.bead_id) + "</td>"
        + '<td><span class="pill ' + cls + '">' + escHtml(r.decision) + "</span></td>"
        + "<td>" + escHtml(r.primary_case) + "</td>"
        + '<td class="num">' + fmtNum(r.before_ns) + "</td>"
        + '<td class="num">' + fmtNum(r.after_ns) + "</td>"
        + '<td class="num">' + escHtml(ratioTxt) + "</td>"
        + "<td>" + escHtml(r.allocs_before_after) + "</td>"
        + "<td>" + escHtml(r.worst_guardrail_and_delta) + "</td>"
        + "</tr>";
    }});
    document.getElementById("ledger-tbody").innerHTML = lhtml;
  }}

  renderTable();
}})();
</script>
</body>
</html>
"""


def _default_write_temp_file(fd: int, content: str) -> None:
    with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(content)
        fh.flush()


def publish_bundle_atomically(
    file_plan: list[tuple[Path, str]],
    *,
    _write_fn: Any = None,
    _replace_fn: Any = None,
) -> None:
    """Stage every rendered artifact beside its destination and commit atomically with rollback.

    Registers every temp file immediately upon exclusive creation so mid-write
    failures leave zero stray temp files, and preserves backup files whenever a
    rollback rename fails while reporting their recovery path on stderr.
    """
    write_fn = _write_fn if _write_fn is not None else _default_write_temp_file
    replace_fn = _replace_fn if _replace_fn is not None else os.replace
    pid = os.getpid()
    created_temps: list[Path] = []
    staged: list[tuple[Path, Path]] = []
    backups: list[tuple[Path, Path | None]] = []
    committed: list[tuple[Path, Path | None]] = []

    try:
        # Phase 1: create directories and exclusively stage all temp files,
        # registering each path immediately on creation before writing bytes.
        for idx, (dest, content) in enumerate(file_plan):
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp_path = dest.parent / f".{dest.name}.tmp.{pid}.{idx}"
            fd = os.open(tmp_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
            created_temps.append(tmp_path)
            try:
                write_fn(fd, content)
            except BaseException:
                # Close fd if custom write_fn failed before taking ownership.
                try:
                    os.close(fd)
                except OSError:
                    pass
                raise
            staged.append((tmp_path, dest))

        # Phase 2: snapshot existing destinations so a mid-commit error restores prior bytes.
        for idx, (_, dest) in enumerate(staged):
            if dest.exists() and dest.is_file():
                bak_path = dest.parent / f".{dest.name}.bak.{pid}.{idx}"
                bak_fd = os.open(bak_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
                backups.append((dest, bak_path))
                with os.fdopen(bak_fd, "wb") as bfh:
                    bfh.write(dest.read_bytes())
                    bfh.flush()
            else:
                backups.append((dest, None))

        # Phase 3: atomically replace every destination.
        for (tmp_path, dest), (_, bak_path) in zip(staged, backups):
            replace_fn(tmp_path, dest)
            committed.append((dest, bak_path))

    except BaseException:
        preserved_backups: set[Path] = set()
        # Roll back every committed file to its exact prior bytes.
        for dest, bak_path in reversed(committed):
            try:
                if bak_path is not None and bak_path.exists():
                    replace_fn(bak_path, dest)
                elif dest.exists() and dest.is_file():
                    dest.unlink()
            except OSError as restore_exc:
                if bak_path is not None and bak_path.exists():
                    preserved_backups.add(bak_path)
                    sys.stderr.write(
                        f"error: rollback restore failed for {dest}; recovery backup preserved at {bak_path}: {restore_exc}\n"
                    )
        # Clean up any leftover temp files (including partial mid-write temps).
        for tmp_path in created_temps:
            try:
                if tmp_path.exists():
                    tmp_path.unlink()
            except OSError:
                pass
        # Clean up unused backups ONLY when not preserved for failed-restore recovery.
        for _, bak_path in backups:
            if bak_path is not None and bak_path not in preserved_backups:
                try:
                    if bak_path.exists():
                        bak_path.unlink()
                except OSError:
                    pass
        raise

    # Phase 4: commit succeeded; remove backups.
    for _, bak_path in backups:
        if bak_path is not None:
            try:
                if bak_path.exists():
                    bak_path.unlink()
            except OSError:
                pass


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Generate deterministic offline SVGs and interactive HTML benchmark dashboards."
    )
    parser.add_argument(
        "--baseline",
        default="verification/benchmarks/w1-baseline",
        help="Baseline CSV directory or file (default: verification/benchmarks/w1-baseline)",
    )
    parser.add_argument(
        "--candidate",
        default="",
        help="Optional candidate CSV directory or file for before-vs-after deltas",
    )
    parser.add_argument(
        "--alloc-input",
        action="append",
        default=[],
        help="Optional allocation accounting CSV/JSON file or directory (repeatable)",
    )
    parser.add_argument(
        "--results-tsv",
        action="append",
        default=[],
        help="Optional optimization results-*.tsv ledger file or directory (repeatable)",
    )
    parser.add_argument(
        "--profile-dir",
        default="",
        help="Optional profiler output directory containing sanitized top-symbols.tsv summaries",
    )
    parser.add_argument(
        "--tags-root",
        default="",
        help="Optional repository root for crates/*/verification/metadata/bench-{tags,inventory}.json",
    )
    parser.add_argument(
        "--control-shift-pct",
        type=float,
        default=20.0,
        help="Flag native controls shifting by more than this percentage between baseline and candidate (default: 20.0)",
    )
    parser.add_argument(
        "--svg-dir",
        default="docs/benchmark-assets",
        help="Output directory for deterministic SVGs (default: docs/benchmark-assets)",
    )
    parser.add_argument(
        "--html-dir",
        default="target/bench-viz",
        help="Output directory for offline interactive HTML dashboard (default: target/bench-viz)",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    if not math.isfinite(args.control_shift_pct) or args.control_shift_pct < 0.0:
        sys.stderr.write("error: --control-shift-pct must be a finite non-negative number\n")
        return 2

    baseline_path = Path(args.baseline)
    if not baseline_path.exists():
        sys.stderr.write(f"error: baseline path not found: {baseline_path}\n")
        return 2

    if args.tags_root:
        tags_root: Path | None = Path(args.tags_root)
    else:
        script_root = Path(__file__).resolve().parent.parent
        tags_root = script_root if (script_root / "crates").is_dir() else None

    try:
        tags_index, inventory_controls, inventory_controls_by_key, known_targets, canonical_cases = (
            load_bench_tags(tags_root)
        )
        has_candidate = bool(args.candidate)
        baseline_keyed, baseline_rows = load_native_csv_dir(
            baseline_path, tags_index, require_single_revision=not has_candidate
        )

        candidate_keyed: dict[tuple[str, str, str], dict[str, Any]] = {}
        candidate_rows: dict[str, dict[str, Any]] = {}
        if has_candidate:
            cand_path = Path(args.candidate)
            if not cand_path.exists():
                sys.stderr.write(f"error: candidate path not found: {cand_path}\n")
                return 2
            candidate_keyed, candidate_rows = load_native_csv_dir(
                cand_path, tags_index, require_single_revision=True
            )

        alloc_rows = load_alloc_inputs(args.alloc_input)
        results_rows = load_results_tsvs(args.results_tsv, registered_cases=canonical_cases)

        profile_dir = Path(args.profile_dir) if args.profile_dir else None
        profile_entries, staged_profiles = discover_and_stage_profile_summaries(
            profile_dir, known_targets=known_targets
        )
    except InputValidationError as exc:
        sys.stderr.write(f"error: {exc}\n")
        return 2

    # Same-revision charts strictly use ONE dataset (candidate if supplied, else baseline).
    if candidate_keyed:
        active_keyed = candidate_keyed
        active_rows = candidate_rows
        active_label = "Candidate"
        provenance = load_provenance(Path(args.candidate))
    else:
        active_keyed = baseline_keyed
        active_rows = baseline_rows
        active_label = "Baseline"
        provenance = load_provenance(baseline_path)

    control_shifts = detect_control_shifts(baseline_keyed, candidate_keyed, args.control_shift_pct)

    # Render and XML-validate all SVGs and HTML in memory before touching output directories.
    svgs = {
        "scaling-curves.svg": render_scaling_curves_svg(active_rows, provenance),
        "speedup-ratios.svg": render_speedup_ratios_svg(
            active_keyed, inventory_controls_by_key, inventory_controls, provenance, active_label
        ),
        "alloc-scaling.svg": render_alloc_scaling_svg(alloc_rows, provenance),
        "opt-deltas.svg": render_opt_deltas_svg(
            baseline_keyed,
            baseline_rows,
            candidate_rows,
            results_rows,
            inventory_controls_by_key,
            inventory_controls,
            provenance,
        ),
    }
    for filename, svg_content in sorted(svgs.items()):
        try:
            ET.fromstring(svg_content)
        except ET.ParseError as exc:
            sys.stderr.write(f"error: rendered {filename} failed XML validation: {exc}\n")
            return 1

    html_content = render_html_dashboard(
        baseline_keyed=baseline_keyed,
        candidate_keyed=candidate_keyed,
        alloc_rows=alloc_rows,
        results_rows=results_rows,
        profile_entries=profile_entries,
        control_shifts=control_shifts,
        control_shift_pct=args.control_shift_pct,
        provenance=provenance,
        svgs=svgs,
    )

    svg_dir = Path(args.svg_dir)
    html_dir = Path(args.html_dir)

    file_plan: list[tuple[Path, str]] = []
    for filename in sorted(svgs.keys()):
        file_plan.append((svg_dir / filename, svgs[filename]))
    for rel_profile in sorted(staged_profiles.keys()):
        file_plan.append((html_dir / rel_profile, staged_profiles[rel_profile]))
    file_plan.append((html_dir / "index.html", html_content))

    try:
        publish_bundle_atomically(file_plan)
    except OSError as exc:
        sys.stderr.write(f"error: failed to publish visualization bundle atomically: {exc}\n")
        return 1

    if control_shifts:
        top = control_shifts[0]
        sys.stderr.write(
            f"warning: {len(control_shifts)} control case(s) shifted > {args.control_shift_pct:.1f}% "
            f"between baseline and candidate (max: {top['case']} {top['factor']:.2f}x, {top['shift_pct']:.1f}%)\n"
        )

    sys.stdout.write(
        f"bench-visualize: wrote {len(svgs)} SVGs to {svg_dir} and index.html to {html_dir} "
        f"({len(baseline_rows)} baseline rows, {len(candidate_rows)} candidate rows, "
        f"{len(alloc_rows)} alloc rows, {len(results_rows)} ledger rows, "
        f"{len(control_shifts)} control shifts)\n"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
