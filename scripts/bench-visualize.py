#!/usr/bin/env python3
"""Offline deterministic benchmark visualizer for Frost.

Uses Python 3 standard library only (`python3 -I` safe). Emits:
  1. Sanitized, byte-deterministic relative SVGs under `--svg-dir`:
     - scaling-curves.svg  (log-X multi-size ns/op with within-run min-max, n=7 bands)
     - speedup-ratios.svg  (symmetric log-ratio std/frost showing wins, losses, and REVERTs)
     - alloc-scaling.svg   (allocation-count & bytes-allocated bars from stats_alloc)
     - opt-deltas.svg      (before-vs-after optimization deltas and Karpathy TSV ledger)
  2. Self-contained offline HTML dashboard under `--html-dir/index.html`
     (zero external URLs, strict allowlist PII/path/timestamp stripping, HTML-escaped).
"""

from __future__ import annotations

import argparse
import csv
import html
import json
import math
import os
import re
import sys
from pathlib import Path
from typing import Any

# Strict allowlists for external JSON inputs so hostnames, paths, and timestamps
# never enter emitted SVGs or HTML dashboards.
ALLOWED_TAG_FIELDS = frozenset(
    {"name", "family", "crate", "op", "size", "role", "hit_rate", "tier", "tags"}
)

# Regexes used to scrub accidental PII, paths, hostnames, or timestamps from any
# free-text label (notes, symbol names, case names, etc.).
_RE_UNIX_HOME = re.compile(r"/(?:Users|home|private/var|tmp|var/folders)/[^\s\"'<>|,;()]+")
_RE_WIN_HOME = re.compile(r"[A-Za-z]:\\Users\\[^\s\"'<>|,;()]+")
_RE_ISO_TS = re.compile(
    r"\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\b"
)
_RE_RUN_ID = re.compile(r"\brun-\d{8}T\d{6}Z\.[A-Za-z0-9_-]+\b")
_RE_URL = re.compile(r"https?://[^\s\"'<>]+", re.IGNORECASE)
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


def sanitize_text(raw: Any, max_len: int = 160) -> str:
    """Strip paths, timestamps, URLs, control chars, and env user/home values."""
    if raw is None:
        return ""
    text = str(raw)
    text = "".join(ch if (ch == " " or ch >= "\x20") else " " for ch in text)
    text = _RE_URL.sub("[redacted-url]", text)
    text = _RE_UNIX_HOME.sub("[redacted-path]", text)
    text = _RE_WIN_HOME.sub("[redacted-path]", text)
    text = _RE_ISO_TS.sub("[redacted-ts]", text)
    text = _RE_RUN_ID.sub("[redacted-run]", text)
    for env_key in ("HOME", "USER", "LOGNAME", "USERNAME"):
        val = os.environ.get(env_key, "")
        if val and len(val) >= 3 and val in text:
            text = text.replace(val, "[redacted]")
    text = " ".join(text.split())
    if len(text) > max_len:
        text = text[: max_len - 3] + "..."
    return text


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
    return f"{r:.2f}x"


def infer_meta_from_case(case_name: str, crate_hint: str = "") -> dict[str, Any]:
    """Mirror crates/frost-test-support/src/bench.rs derive_case_meta fallback."""
    parts = case_name.split(".")
    tier = "scaling" if parts and parts[0] == "scaling" else "default"
    role = "frost"
    for p in parts:
        if p in (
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
        ) or p.endswith("_control") or p.startswith("std_"):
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
    family = parts[1] if len(parts) > 1 and parts[0] in ("normal", "scaling") else (parts[0] if parts else "unknown")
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


def load_bench_tags(tags_root: Path | None) -> dict[str, dict[str, Any]]:
    """Load crates/*/verification/metadata/bench-tags.json via strict allowlist."""
    meta_by_case: dict[str, dict[str, Any]] = {}
    if tags_root is None or not tags_root.is_dir():
        return meta_by_case
    crates_dir = tags_root / "crates"
    if not crates_dir.is_dir():
        return meta_by_case
    for tag_file in sorted(crates_dir.glob("*/verification/metadata/bench-tags.json")):
        try:
            payload = json.loads(tag_file.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(payload, dict) or payload.get("schema") != "frost-bench-tags/1":
            continue
        pkg = sanitize_text(payload.get("package", ""), max_len=64)
        targets = payload.get("targets")
        if not isinstance(targets, dict):
            continue
        for target_name in sorted(targets.keys()):
            entries = targets[target_name]
            if not isinstance(entries, list):
                continue
            for entry in entries:
                if not isinstance(entry, dict):
                    continue
                name = entry.get("name")
                if not isinstance(name, str) or not name:
                    continue
                clean: dict[str, Any] = {}
                for k in ALLOWED_TAG_FIELDS:
                    if k in entry:
                        clean[k] = entry[k]
                clean["name"] = sanitize_text(name, max_len=160)
                clean["family"] = sanitize_text(clean.get("family", "unknown"), max_len=64)
                clean["crate"] = sanitize_text(clean.get("crate", pkg or "unknown"), max_len=64)
                clean["op"] = sanitize_text(clean.get("op", "run"), max_len=64)
                clean["role"] = sanitize_text(clean.get("role", "frost"), max_len=32)
                clean["tier"] = sanitize_text(clean.get("tier", "default"), max_len=32)
                sz = clean.get("size")
                clean["size"] = int(sz) if isinstance(sz, int) else None
                hr = clean.get("hit_rate")
                clean["hit_rate"] = int(hr) if isinstance(hr, int) else None
                raw_tags = clean.get("tags")
                if isinstance(raw_tags, list):
                    clean["tags"] = sorted(
                        {sanitize_text(t, max_len=64) for t in raw_tags if isinstance(t, str) and t}
                    )
                else:
                    clean["tags"] = []
                meta_by_case[clean["name"]] = clean
    return meta_by_case


def _crate_hint_from_filename(path: Path) -> str:
    stem = path.stem
    if "." in stem:
        prefix = stem.split(".", 1)[0]
        if prefix.startswith("frost-"):
            return prefix
    return ""


def load_native_csv_dir(
    root: Path, tags_index: dict[str, dict[str, Any]]
) -> dict[str, dict[str, Any]]:
    """Load all 12-column native benchmark CSVs under root and root/native."""
    rows: dict[str, dict[str, Any]] = {}
    csv_files: list[Path] = []
    if root.is_file() and root.suffix == ".csv":
        csv_files = [root]
    elif root.is_dir():
        candidates = list(root.glob("*.csv"))
        native_dir = root / "native"
        if native_dir.is_dir():
            candidates.extend(native_dir.glob("*.csv"))
        csv_files = sorted({p.resolve() for p in candidates})

    for csv_path in csv_files:
        try:
            lines = csv_path.read_text(encoding="utf-8").splitlines()
        except OSError:
            continue
        data_lines = [ln for ln in lines if ln.strip() and not ln.lstrip().startswith("#")]
        if not data_lines:
            continue
        header = [h.strip() for h in data_lines[0].split(",")]
        if len(header) < 5 or header[0] != "case" or header[2] != "median_ns":
            continue
        crate_hint = _crate_hint_from_filename(csv_path)
        reader = csv.DictReader(data_lines)
        for rec in reader:
            case_raw = (rec.get("case") or "").strip()
            if not case_raw:
                continue
            try:
                median_ns = float(rec["median_ns"])
                min_ns = float(rec["min_ns"])
                max_ns = float(rec["max_ns"])
                iterations = int(float(rec["iterations"]))
            except (KeyError, TypeError, ValueError):
                continue
            if not (math.isfinite(median_ns) and math.isfinite(min_ns) and math.isfinite(max_ns)):
                continue
            case_name = sanitize_text(case_raw, max_len=160)
            meta = tags_index.get(case_name)
            if meta is None:
                meta = infer_meta_from_case(case_name, crate_hint=crate_hint)
            else:
                meta = dict(meta)
                if crate_hint and meta.get("crate") in ("", "unknown"):
                    meta["crate"] = crate_hint
            rows[case_name] = {
                "case": case_name,
                "iterations": iterations,
                "median_ns": median_ns,
                "min_ns": min_ns,
                "max_ns": max_ns,
                "family": meta["family"],
                "crate": meta["crate"],
                "op": meta["op"],
                "size": meta["size"],
                "role": meta["role"],
                "hit_rate": meta["hit_rate"],
                "tier": meta["tier"],
                "tags": list(meta["tags"]),
                "source": sanitize_text(csv_path.name, max_len=96),
            }
    return rows


def load_alloc_inputs(paths: list[str]) -> list[dict[str, Any]]:
    """Load allocation accounting baselines from CSV or JSON files/directories."""
    files: list[Path] = []
    for raw in paths:
        for part in raw.split(","):
            part = part.strip()
            if not part:
                continue
            p = Path(part)
            if p.is_dir():
                files.extend(sorted(p.glob("*.json")))
                files.extend(sorted(p.glob("*.csv")))
            elif p.is_file():
                files.append(p)
    entries: dict[str, dict[str, Any]] = {}
    for fp in sorted({f.resolve() for f in files}):
        try:
            text = fp.read_text(encoding="utf-8")
        except OSError:
            continue
        if fp.suffix.lower() == ".json":
            try:
                data = json.loads(text)
            except json.JSONDecodeError:
                continue
            items = data.get("cases", []) if isinstance(data, dict) else (data if isinstance(data, list) else [])
            for item in items:
                if not isinstance(item, dict):
                    continue
                name = sanitize_text(item.get("case") or item.get("name") or "", max_len=120)
                if not name:
                    continue
                try:
                    allocs = int(item.get("allocs", item.get("allocations", 0)))
                    reallocs = int(item.get("reallocs", item.get("reallocations", 0)))
                    nbytes = int(item.get("bytes", item.get("bytes_allocated", 0)))
                except (TypeError, ValueError):
                    continue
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
            lines = [ln for ln in text.splitlines() if ln.strip() and not ln.lstrip().startswith("#")]
            if len(lines) < 2:
                continue
            reader = csv.DictReader(lines)
            for rec in reader:
                name = sanitize_text(rec.get("case") or rec.get("name") or "", max_len=120)
                if not name:
                    continue
                try:
                    allocs = int(float(rec.get("allocs") or rec.get("allocations") or 0))
                    reallocs = int(float(rec.get("reallocs") or rec.get("reallocations") or 0))
                    nbytes = int(float(rec.get("bytes") or rec.get("bytes_allocated") or 0))
                except (TypeError, ValueError):
                    continue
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


def _opt_int(val: Any) -> int | None:
    if val is None or val == "":
        return None
    try:
        return int(float(val))
    except (TypeError, ValueError):
        return None


def load_results_tsvs(paths: list[str]) -> list[dict[str, Any]]:
    """Load unified Karpathy TSV ledger rows (preserving KEEP, REVERT, BLOCKED)."""
    files: list[Path] = []
    for raw in paths:
        for part in raw.split(","):
            part = part.strip()
            if not part:
                continue
            p = Path(part)
            if p.is_file():
                files.append(p)
            elif p.is_dir():
                files.extend(sorted(p.glob("*.tsv")))
    rows: list[dict[str, Any]] = []
    for fp in sorted({f.resolve() for f in files}):
        try:
            text = fp.read_text(encoding="utf-8")
        except OSError:
            continue
        lines = [ln for ln in text.splitlines() if ln.strip()]
        if len(lines) < 2:
            continue
        reader = csv.DictReader(lines, delimiter="\t")
        for rec in reader:
            hyp_id = sanitize_text(rec.get("hyp_id") or "", max_len=48)
            decision = sanitize_text(rec.get("decision") or "", max_len=24).upper()
            primary_case = sanitize_text(rec.get("primary_case") or "", max_len=120)
            if not hyp_id and not primary_case:
                continue
            try:
                before_ns = float(rec.get("before_ns") or 0.0)
                after_ns = float(rec.get("after_ns") or 0.0)
            except ValueError:
                before_ns, after_ns = 0.0, 0.0
            try:
                speedup = float(rec.get("speedup_ratio") or 0.0)
            except ValueError:
                speedup = (before_ns / after_ns) if after_ns > 0 and before_ns > 0 else 1.0
            if speedup <= 0.0 and before_ns > 0.0 and after_ns > 0.0:
                speedup = before_ns / after_ns
            if not math.isfinite(speedup) or speedup <= 0.0:
                speedup = 1.0
            rows.append(
                {
                    "iter": sanitize_text(rec.get("iter") or "", max_len=16),
                    "hyp_id": hyp_id or "unknown",
                    "bead_id": sanitize_text(rec.get("bead_id") or "", max_len=32),
                    "decision": decision or "UNKNOWN",
                    "bench_target": sanitize_text(rec.get("bench_target") or "", max_len=64),
                    "primary_case": primary_case,
                    "before_ns": before_ns,
                    "after_ns": after_ns,
                    "speedup_ratio": speedup,
                    "allocs_before_after": sanitize_text(
                        rec.get("allocs_before_after") or "n/a", max_len=32
                    ),
                    "bytes_before_after": sanitize_text(
                        rec.get("bytes_before_after") or "n/a", max_len=40
                    ),
                    "worst_guardrail_and_delta": sanitize_text(
                        rec.get("worst_guardrail_and_delta") or "none", max_len=96
                    ),
                    "notes": sanitize_text(rec.get("notes") or "", max_len=140),
                }
            )
    rows.sort(key=lambda r: (r["iter"], r["hyp_id"], r["primary_case"], r["decision"]))
    return rows


def discover_profile_summaries(profile_dir: Path | None, html_dir: Path) -> list[dict[str, Any]]:
    """Find sanitized profiler top-symbols.tsv files for relative HTML links."""
    out: list[dict[str, Any]] = []
    if profile_dir is None or not profile_dir.is_dir():
        return out
    for tsv in sorted(profile_dir.rglob("top-symbols.tsv")):
        try:
            rel = os.path.relpath(tsv.resolve(), html_dir.resolve()).replace(os.sep, "/")
        except ValueError:
            continue
        if rel.startswith("/") or ".." in rel.split("/")[:1] and False:
            continue
        top_syms: list[str] = []
        try:
            for ln in tsv.read_text(encoding="utf-8").splitlines()[1:6]:
                cols = ln.split("\t")
                if len(cols) >= 3:
                    top_syms.append(f"{sanitize_text(cols[2], 72)} ({sanitize_text(cols[1], 16)})")
        except OSError:
            pass
        label = sanitize_text(tsv.parent.name, max_len=64)
        out.append({"label": label, "rel_path": rel, "top_symbols": top_syms})
    return out


def lookup_divisor(family: str) -> float:
    return 512.0 if family == "bimap" else 256.0


def extract_normal_scaling_series(
    rows: dict[str, dict[str, Any]],
) -> tuple[dict[str, list[dict[str, float]]], dict[str, list[dict[str, float]]]]:
    """Collect (N, ns/op median/min/max) points for normal/scaling hit_50 lookups."""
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
        # Prefer `normal.` over `scaling.` if both define the exact same size.
        fam_bucket = target_map.setdefault(fam, {})
        if size not in fam_bucket or parts[0] == "normal":
            fam_bucket[size] = pt

    def _to_sorted(src: dict[str, dict[int, dict[str, float]]]) -> dict[str, list[dict[str, float]]]:
        return {fam: [pts[n] for n in sorted(pts.keys())] for fam, pts in sorted(src.items())}

    return _to_sorted(frost_pts), _to_sorted(std_pts)


def pair_speedup_cases(rows: dict[str, dict[str, Any]]) -> list[dict[str, Any]]:
    """Pair Frost vs Control cases cleanly for symmetric log-ratio visualization."""
    pairs: list[dict[str, Any]] = []
    seen_labels: set[str] = set()

    def add_pair(label: str, group: str, frost_key: str, ctrl_key: str) -> None:
        if label in seen_labels:
            return
        fr = rows.get(frost_key)
        ct = rows.get(ctrl_key)
        if not fr or not ct or fr["median_ns"] <= 0.0 or ct["median_ns"] <= 0.0:
            return
        seen_labels.add(label)
        ratio = ct["median_ns"] / fr["median_ns"]
        pairs.append(
            {
                "label": sanitize_text(label, 52),
                "group": group,
                "frost_case": frost_key,
                "control_case": ctrl_key,
                "frost_ns": fr["median_ns"],
                "control_ns": ct["median_ns"],
                "ratio": ratio,
                "kind": "baseline",
            }
        )

    # 1. Curated representative pairs for full W1 datasets (showing wins AND losses honestly).
    curated = [
        ("OrderedMap n65536 iter", "Normal", "normal.ordered_map.n65536.frost.iter", "normal.ordered_map.n65536.std.iter"),
        ("OrderedMap n65536 lookup", "Normal", "normal.ordered_map.n65536.frost.lookup.hit_50", "normal.ordered_map.n65536.std.lookup.hit_50"),
        ("OrderedMap n4096 lookup", "Normal", "normal.ordered_map.n4096.frost.lookup.hit_50", "normal.ordered_map.n4096.std.lookup.hit_50"),
        ("OrderedBag n65536 build", "Normal", "normal.ordered_bag.n65536.frost.build", "normal.ordered_bag.n65536.std.build"),
        ("OrderedBag n65536 lookup", "Normal", "normal.ordered_bag.n65536.frost.lookup.hit_50", "normal.ordered_bag.n65536.std.lookup.hit_50"),
        ("OrderedMultimap n65536 build", "Normal", "normal.ordered_multimap.n65536.frost.build", "normal.ordered_multimap.n65536.std.build"),
        ("OrderedMultimap n65536 lookup", "Normal", "normal.ordered_multimap.n65536.frost.lookup.hit_50", "normal.ordered_multimap.n65536.std.lookup.hit_50"),
        ("HashMultimap n65536 build", "Normal", "normal.hash_multimap.n65536.frost.build", "normal.hash_multimap.n65536.std.build"),
        ("HashMultimap n65536 lookup", "Normal", "normal.hash_multimap.n65536.frost.lookup.hit_50", "normal.hash_multimap.n65536.std.lookup.hit_50"),
        ("Bimap n65536 iter", "Normal", "normal.bimap.n65536.frost.iter", "normal.bimap.n65536.std.iter"),
        ("Bimap n65536 lookup", "Normal", "normal.bimap.n65536.frost.lookup.hit_50", "normal.bimap.n65536.std.lookup.hit_50"),
        ("HashMap n65536 lookup", "Normal", "normal.hash_map.n65536.frost.lookup.hit_50", "normal.hash_map.n65536.std.lookup.hit_50"),
        ("HashSet n4096 iter", "Normal", "normal.hash_set.n4096.frost.iter", "normal.hash_set.n4096.std.iter"),
        ("OrderedSet n65536 intersect", "SetOps", "ordered.65536.frost_count", "ordered.65536.std_count"),
        ("Roaring intersect", "SetOps", "roaring.frost_count", "roaring.native_count"),
        ("IntervalMap 256B n262k get", "Interval", "interval_idx.payload.256b.n262144.hit_50.interval_map.get", "interval_idx.payload.256b.n262144.hit_50.btree_interval_map.get"),
        ("IntervalSet n16k contains", "Interval", "interval_idx.disjoint.4b.n16384.hit_50.interval_set.contains", "interval_idx.disjoint.4b.n16384.hit_50.btree_interval_set.contains"),
        ("IntervalTree n16k stab", "Interval", "interval_idx.tree.4b.n16384.hit_50.interval_tree.stab", "interval_idx.tree.4b.n16384.hit_50.sorted_spans_control.stab"),
        ("PrefixSet urn n16k longest", "Exotic", "prefix.urn.n16384.frozen_prefix_set.longest_prefix", "prefix.urn.n16384.btree_set.longest_prefix"),
        ("LPM ipv4_bgp 10k get", "Exotic", "lpm.ipv4_bgp.4b.n10000.patricia.get", "lpm.ipv4_bgp.4b.n10000.std_hash_by_len.get"),
        ("MPHF map n16k hit_100", "Exotic", "mphf.random_u64.64b.n16384.hit_100.mphf_map.get", "mphf.random_u64.64b.n16384.hit_100.std_hash_map.get"),
        ("BinaryFuse8 n262k hit_0", "Exotic", "filter.random_u64.n262144.hit_0.fuse8.may_contain", "filter.random_u64.n262144.hit_0.std_hash_set.contains"),
        ("BlockedBloom n262k hit_0", "Exotic", "filter.random_u64.n262144.hit_0.blocked_bloom_b10.may_contain", "filter.random_u64.n262144.hit_0.std_hash_set.contains"),
        ("EliasFano gap16 contains", "Exotic", "ef.gap16.contains", "sorted_vec.gap16.contains"),
    ]
    for label, grp, fk, ck in curated:
        add_pair(label, grp, fk, ck)

    # 2. Fallback automatic pairing for minimal test fixtures where curated names aren't present.
    if not pairs:
        for case_name in sorted(rows.keys()):
            if ".frost." in case_name:
                ctrl = case_name.replace(".frost.", ".std.", 1)
                if ctrl in rows:
                    short = case_name.replace("normal.", "").replace("scaling.", "").replace(".frost.", " ")
                    add_pair(short, "Paired", case_name, ctrl)
            elif case_name.endswith(".frost_count"):
                for suffix in (".std_count", ".control_count", ".native_count"):
                    ctrl = case_name[: -len(".frost_count")] + suffix
                    if ctrl in rows:
                        add_pair(case_name[: -len(".frost_count")], "Paired", case_name, ctrl)
                        break

    return pairs


def _svg_header(width: int, height: int, title: str) -> list[str]:
    return [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{esc(title)}">',
        f"  <title>{esc(title)}</title>",
        "  <style>",
        "    text { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; fill: #0f172a; }",
        "    .title { font-size: 16px; font-weight: 700; }",
        "    .subtitle { font-size: 11px; fill: #475569; }",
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


def render_scaling_curves_svg(rows: dict[str, dict[str, Any]]) -> str:
    """Render scaling-curves.svg with log-X sizes and within-run min-max, n=7 bands."""
    width, height = 1040, 470
    frost_pts, std_pts = extract_normal_scaling_series(rows)

    out = _svg_header(width, height, "Frost Multi-Size Lookup Scaling Curves (ns/op)")
    out.append(
        '  <text x="24" y="30" class="title">Multi-Size 50%-Hit Lookup Scaling (ns/op, Log-X N)</text>'
    )
    out.append(
        '  <text x="24" y="48" class="subtitle">Solid: Frost median with shaded band &amp; whiskers (within-run min&#x2013;max, n=7). Dashed: std::collections control.</text>'
    )

    # Fallback if fixture has generic sized rows without normal.lookup.hit_50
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
                '  <text x="520" y="240" text-anchor="middle" class="panel-title">No multi-size benchmark series found in input CSVs.</text>'
            )
            out.append("</svg>\n")
            return "\n".join(out)
        _draw_scaling_panel(
            out,
            x0=72,
            y0=78,
            pw=920,
            ph=310,
            title="Sized Benchmark Series (ns, within-run min-max, n=7)",
            series=[(k, k, PALETTE[i % len(PALETTE)], pts, False) for i, (k, pts) in enumerate(sorted(generic.items()))],
        )
        out.append("</svg>\n")
        return "\n".join(out)

    # Panel 1: Ordered families vs BTreeMap control
    ordered_series: list[tuple[str, str, str, list[dict[str, float]], bool]] = []
    for fam, label, color in NORMAL_FAMILIES_ORDERED:
        if fam in frost_pts:
            ordered_series.append((fam, label, color, frost_pts[fam], False))
    if "ordered_map" in std_pts:
        ordered_series.append(("std_btree", "std::BTreeMap (ref)", "#475569", std_pts["ordered_map"], True))

    # Panel 2: Hashed families vs HashMap control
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
    # Round y_max nicely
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

    # Horizontal grid + Y ticks
    tick_val = 0.0
    while tick_val <= y_top + 1e-9:
        yy = sy(tick_val)
        out.append(f'  <line x1="{x0}" y1="{yy:.1f}" x2="{x0 + pw}" y2="{yy:.1f}" class="grid" />')
        label = f"{tick_val:.0f}" if nice_step >= 1.0 else f"{tick_val:.1f}"
        out.append(f'  <text x="{x0 - 8}" y="{yy + 3.5:.1f}" text-anchor="end" class="tick">{label}</text>')
        tick_val += nice_step

    # Vertical grid + X ticks (present N values, thinned if crowded)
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

    # Axes
    out.append(f'  <line x1="{x0}" y1="{y0 + ph}" x2="{x0 + pw}" y2="{y0 + ph}" class="axis" />')
    out.append(f'  <line x1="{x0}" y1="{y0}" x2="{x0}" y2="{y0 + ph}" class="axis" />')
    out.append(
        f'  <text x="{x0 + pw / 2:.1f}" y="{y0 + ph + 32}" text-anchor="middle" class="axis-label">Logical Size N (log scale)</text>'
    )
    out.append(
        f'  <text x="{x0 - 46}" y="{y0 + ph / 2:.1f}" text-anchor="middle" class="axis-label" transform="rotate(-90 {x0 - 46} {y0 + ph / 2:.1f})">ns / op</text>'
    )

    # Shaded within-run min-max bands first
    for _, _, color, pts, is_dashed in series:
        if is_dashed or len(pts) < 2:
            continue
        upper = [f"{sx(p['n']):.1f},{sy(p['max']):.1f}" for p in pts]
        lower = [f"{sx(p['n']):.1f},{sy(p['min']):.1f}" for p in reversed(pts)]
        poly = " ".join(upper + lower)
        out.append(f'  <polygon points="{poly}" fill="{color}" fill-opacity="0.12" />')

    # Series lines, error whiskers, and point markers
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

    # Compact two-column legend below X axis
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
    rows: dict[str, dict[str, Any]], results_rows: list[dict[str, Any]]
) -> str:
    """Render symmetric log-ratio speedup chart (std / frost), including losses & REVERTs."""
    pairs = pair_speedup_cases(rows)
    revert_rows = [r for r in results_rows if r["decision"] == "REVERT"]

    display_items: list[dict[str, Any]] = []
    # Sort baseline pairs from highest ratio down to lowest so both wins & losses are clear
    for p in sorted(pairs, key=lambda x: (-x["ratio"], x["label"])):
        display_items.append(p)
    for r in revert_rows:
        display_items.append(
            {
                "label": sanitize_text(f"{r['hyp_id']} ({r['primary_case']})", 52),
                "group": "REVERT",
                "ratio": r["speedup_ratio"],
                "kind": "revert",
            }
        )

    row_h = 24
    top_pad = 86
    bot_pad = 64
    height = max(240, top_pad + len(display_items) * row_h + bot_pad)
    width = 980
    label_w = 275
    chart_x0 = label_w + 16
    chart_w = 570
    val_x = chart_x0 + chart_w + 14

    out = _svg_header(width, height, "Symmetric Log-Ratio Speedup Chart (std / frost)")
    out.append(
        '  <text x="24" y="30" class="title">Symmetric Log-Ratio Speedup (Control / Frost, 1.0x Parity Centerline)</text>'
    )
    out.append(
        '  <text x="24" y="48" class="subtitle">Right of 1.0x (&gt; 1.0x): Frost faster. Left of 1.0x (&lt; 1.0x): Control faster. Wins, losses, and REVERT rows shown on equal log scale.</text>'
    )

    if not display_items:
        out.append(
            '  <text x="490" y="140" text-anchor="middle" class="panel-title">No Frost-vs-Control pairs found in input CSVs.</text>'
        )
        out.append("</svg>\n")
        return "\n".join(out)

    # Symmetric log2 range capped at +/- 4 (1/16x .. 16x) so normal deltas stay readable,
    # while still honestly labeling extreme wins/losses (e.g. 100x) with a cap marker.
    max_abs_log = max(abs(math.log2(max(it["ratio"], 1e-6))) for it in display_items)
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
    chart_h = len(display_items) * row_h

    # Shaded left/right regions
    out.append(
        f'  <rect x="{chart_x0}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#fff7ed" />'
    )
    out.append(
        f'  <rect x="{center_x:.1f}" y="{top_pad - 6}" width="{chart_w / 2.0:.1f}" height="{chart_h + 12}" fill="#f0fdfa" />'
    )

    # Symmetric tick grid
    exp_int = int(domain_exp)
    for e in range(-exp_int, exp_int + 1):
        val = 2.0**e
        xx, _ = rx(val)
        cls = "axis" if e == 0 else "grid"
        out.append(f'  <line x1="{xx:.1f}" y1="{top_pad - 6}" x2="{xx:.1f}" y2="{top_pad + chart_h + 6}" class="{cls}" />')
        if e < 0:
            lbl = f"1/{int(2**(-e))}x"
        else:
            lbl = f"{int(val)}x" if e > 0 else "1.0x"
        out.append(f'  <text x="{xx:.1f}" y="{top_pad - 12}" text-anchor="middle" class="tick">{lbl}</text>')
        out.append(f'  <text x="{xx:.1f}" y="{top_pad + chart_h + 22}" text-anchor="middle" class="tick">{lbl}</text>')

    out.append(
        f'  <text x="{chart_x0 + 8}" y="{top_pad + chart_h + 42}" class="subtitle">&lt;&#x2014; Control faster (&lt; 1.0x)</text>'
    )
    out.append(
        f'  <text x="{chart_x0 + chart_w - 8}" y="{top_pad + chart_h + 42}" text-anchor="end" class="subtitle">Frost faster (&gt; 1.0x) &#x2014;&gt;</text>'
    )

    for idx, item in enumerate(display_items):
        cy = top_pad + idx * row_h + row_h / 2.0
        ratio = item["ratio"]
        tx, clamped = rx(ratio)
        is_revert = item["kind"] == "revert"
        is_win = ratio >= 1.0

        out.append(
            f'  <text x="{label_w}" y="{cy + 3.5:.1f}" text-anchor="end" class="tick">{esc(item["label"])}</text>'
        )

        bx = min(center_x, tx)
        bw = max(abs(tx - center_x), 2.0)
        if is_revert:
            out.append(
                f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#fee2e2" stroke="#b91c1c" stroke-width="1.4" stroke-dasharray="3,2" rx="2" />'
            )
            badge = f"{format_ratio(ratio)} [REVERT]"
            val_color = "#b91c1c"
        elif is_win:
            out.append(
                f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#0d9488" rx="2" />'
            )
            badge = f"{format_ratio(ratio)}" + (" (capped)" if clamped else "")
            val_color = "#0f766e"
        else:
            out.append(
                f'  <rect x="{bx:.1f}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="#d97706" rx="2" />'
            )
            badge = f"{format_ratio(ratio)}" + (" (capped)" if clamped else "")
            val_color = "#b45309"
        out.append(
            f'  <text x="{val_x}" y="{cy + 3.5:.1f}" class="val" style="fill:{val_color}">{esc(badge)}</text>'
        )

    out.append("</svg>\n")
    return "\n".join(out)


def render_alloc_scaling_svg(alloc_rows: list[dict[str, Any]]) -> str:
    """Render allocation-count and bytes-allocated scaling bars from stats_alloc."""
    width = 980
    if not alloc_rows:
        height = 240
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
        out.append("</svg>\n")
        return "\n".join(out)

    # Sort deterministically by bytes descending, then allocs descending, then case name
    sorted_rows = sorted(alloc_rows, key=lambda r: (-r["bytes"], -r["allocs"], r["case"]))
    # Cap at 28 rows for clean SVG readability (all rows remain in interactive HTML)
    display = sorted_rows[:28]

    row_h = 24
    top_pad = 86
    bot_pad = 44
    height = max(240, top_pad + len(display) * row_h + bot_pad)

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
        # Left bar: allocations
        aw = (r["allocs"] / max_allocs) * p1_w if r["allocs"] > 0 else 2.0
        acolor = "#0d9488" if r["allocs"] == 0 else "#2563eb"
        out.append(
            f'  <rect x="{p1_x}" y="{cy - 6:.1f}" width="{aw:.1f}" height="12" fill="{acolor}" rx="2" />'
        )
        albl = f"{r['allocs']}" + (f" (+{r['reallocs']}r)" if r["reallocs"] > 0 else "")
        out.append(
            f'  <text x="{p1_x + aw + 6:.1f}" y="{cy + 3.5:.1f}" class="val">{esc(albl)}</text>'
        )
        # Right bar: bytes
        bw = (r["bytes"] / max_bytes) * p2_w if r["bytes"] > 0 else 2.0
        bcolor = "#0d9488" if r["bytes"] == 0 else "#7c3aed"
        out.append(
            f'  <rect x="{p2_x}" y="{cy - 6:.1f}" width="{bw:.1f}" height="12" fill="{bcolor}" rx="2" />'
        )
        out.append(
            f'  <text x="{p2_x + bw + 6:.1f}" y="{cy + 3.5:.1f}" class="val">{esc(format_bytes(float(r["bytes"])))}</text>'
        )

    out.append("</svg>\n")
    return "\n".join(out)


def render_opt_deltas_svg(
    baseline_rows: dict[str, dict[str, Any]],
    candidate_rows: dict[str, dict[str, Any]],
    results_rows: list[dict[str, Any]],
) -> str:
    """Render before-vs-after optimization deltas from results TSV and/or candidate CSVs."""
    items: list[dict[str, Any]] = []
    mode_subtitle = ""

    if results_rows:
        mode_subtitle = "Karpathy BAAB optimization ledger (KEEP solid, REVERT hollow dashed, symmetric log2 ratio)."
        for r in results_rows:
            items.append(
                {
                    "label": sanitize_text(f"{r['hyp_id']}: {r['primary_case']}", 54),
                    "ratio": r["speedup_ratio"],
                    "decision": r["decision"],
                    "meta": f"{r['allocs_before_after']} allocs",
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
                        "decision": "CANDIDATE",
                        "meta": f"{format_ns(b)} -> {format_ns(c)}",
                    }
                )
        # Show biggest movers (both improvements and regressions honestly!)
        matched.sort(key=lambda x: (-abs(math.log2(max(x["ratio"], 1e-6))), x["label"]))
        top_movers = matched[:24]
        top_movers.sort(key=lambda x: (-x["ratio"], x["label"]))
        items = top_movers
    else:
        # Wave W1 baseline-only mode: honestly list baseline latency gaps awaiting Phase 2.
        mode_subtitle = "Wave W1 Baseline — Pending Phase 2 Candidate Runs (current std/frost < 1.0x optimization targets)."
        pairs = [p for p in pair_speedup_cases(baseline_rows) if p["ratio"] < 1.0]
        pairs.sort(key=lambda p: (p["ratio"], p["label"]))
        for p in pairs[:18]:
            items.append(
                {
                    "label": sanitize_text(p["label"], 54),
                    "ratio": p["ratio"],
                    "decision": "BASELINE",
                    "meta": f"{format_ns(p['frost_ns'])} vs {format_ns(p['control_ns'])}",
                }
            )

    row_h = 25
    top_pad = 86
    bot_pad = 64
    height = max(240, top_pad + len(items) * row_h + bot_pad)
    width = 980
    label_w = 290
    chart_x0 = label_w + 16
    chart_w = 480
    val_x = chart_x0 + chart_w + 14

    out = _svg_header(width, height, "Optimization Before-vs-After Deltas")
    out.append('  <text x="24" y="30" class="title">Optimization Deltas (Before / After Ratio)</text>')
    out.append(f'  <text x="24" y="48" class="subtitle">{esc(mode_subtitle)}</text>')

    if not items:
        out.append(
            '  <text x="490" y="140" text-anchor="middle" class="panel-title">No candidate delta rows or baseline gaps to plot.</text>'
        )
        out.append("</svg>\n")
        return "\n".join(out)

    max_abs_log = max(abs(math.log2(max(it["ratio"], 1e-6))) for it in items)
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
        out.append(f'  <line x1="{xx:.1f}" y1="{top_pad - 6}" x2="{xx:.1f}" y2="{top_pad + chart_h + 6}" class="{cls}" />')
        lbl = f"1/{int(2**(-e))}x" if e < 0 else (f"{int(val)}x" if e > 0 else "1.0x")
        out.append(f'  <text x="{xx:.1f}" y="{top_pad - 12}" text-anchor="middle" class="tick">{lbl}</text>')
        out.append(f'  <text x="{xx:.1f}" y="{top_pad + chart_h + 22}" text-anchor="middle" class="tick">{lbl}</text>')

    for idx, it in enumerate(items):
        cy = top_pad + idx * row_h + row_h / 2.0
        ratio = it["ratio"]
        tx = rx(ratio)
        bx = min(center_x, tx)
        bw = max(abs(tx - center_x), 2.0)
        dec = it["decision"]
        out.append(
            f'  <text x="{label_w}" y="{cy + 3.5:.1f}" text-anchor="end" class="tick">{esc(it["label"])}</text>'
        )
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
    out.append("</svg>\n")
    return "\n".join(out)


def render_html_dashboard(
    baseline_rows: dict[str, dict[str, Any]],
    candidate_rows: dict[str, dict[str, Any]],
    alloc_rows: list[dict[str, Any]],
    results_rows: list[dict[str, Any]],
    profile_links: list[dict[str, Any]],
    svgs: dict[str, str],
) -> str:
    """Render a 100% self-contained offline interactive HTML dashboard."""
    table_rows: list[dict[str, Any]] = []
    for name in sorted(baseline_rows.keys()):
        r = baseline_rows[name]
        cand = candidate_rows.get(name)
        delta_ratio = (
            round(r["median_ns"] / cand["median_ns"], 4)
            if cand and cand["median_ns"] > 0.0
            else None
        )
        table_rows.append(
            {
                "case": r["case"],
                "crate": r["crate"],
                "family": r["family"],
                "op": r["op"],
                "size": r["size"],
                "role": r["role"],
                "hit_rate": r["hit_rate"],
                "tier": r["tier"],
                "tags": r["tags"],
                "median_ns": round(r["median_ns"], 3),
                "min_ns": round(r["min_ns"], 3),
                "max_ns": round(r["max_ns"], 3),
                "candidate_ns": round(cand["median_ns"], 3) if cand else None,
                "delta_ratio": delta_ratio,
            }
        )

    payload = {
        "rows": table_rows,
        "allocs": alloc_rows,
        "results": results_rows,
        "profiles": profile_links,
    }
    json_blob = safe_json_for_script(payload)

    keep_count = sum(1 for r in results_rows if r["decision"] == "KEEP")
    revert_count = sum(1 for r in results_rows if r["decision"] == "REVERT")
    crates_count = len({r["crate"] for r in table_rows})

    svg_blocks = []
    for key, heading in (
        ("scaling-curves.svg", "Multi-Size Scaling Curves"),
        ("speedup-ratios.svg", "Symmetric Log-Ratio Speedups"),
        ("opt-deltas.svg", "Optimization Deltas"),
        ("alloc-scaling.svg", "Allocation Accounting (stats_alloc)"),
    ):
        svg_blocks.append(
            f'<section class="card"><h2>{esc(heading)}</h2><div class="svg-wrap">{svgs[key]}</div></section>'
        )

    profile_html = ""
    if profile_links:
        items_li = []
        for p in profile_links:
            syms = "; ".join(p["top_symbols"]) if p["top_symbols"] else "summary available"
            items_li.append(
                f'<li><a href="{esc(p["rel_path"])}">{esc(p["label"])}</a> '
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
  .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:16px; margin-bottom:18px; }}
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
</style>
</head>
<body>
<header>
  <h1>Frost Offline Benchmark Dashboard</h1>
  <p>Self-contained offline report (zero network assets; paths, hostnames, and timestamps stripped).</p>
</header>
<main>
  <div class="kpis">
    <div class="kpi"><div class="num">{len(table_rows)}</div><div class="lbl">Timed Cases</div></div>
    <div class="kpi"><div class="num">{crates_count}</div><div class="lbl">Crates</div></div>
    <div class="kpi"><div class="num">{len(alloc_rows)}</div><div class="lbl">Allocation Baselines</div></div>
    <div class="kpi"><div class="num">{keep_count} / {revert_count}</div><div class="lbl">Ledger KEEP / REVERT</div></div>
  </div>
  {"".join(svg_blocks)}
  {profile_html}
  <section class="card">
    <h2>Interactive Case Explorer</h2>
    <div class="filters">
      <input id="f-search" type="search" placeholder="Filter case substring..." aria-label="Filter case substring">
      <select id="f-crate" aria-label="Filter crate"><option value="">All crates</option></select>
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
            <th data-col="crate">Crate</th>
            <th data-col="family">Family</th>
            <th data-col="op">Op</th>
            <th data-col="size" class="num">N</th>
            <th data-col="role">Role</th>
            <th data-col="median_ns" class="num">Median (ns)</th>
            <th data-col="min_ns" class="num">Min (ns)</th>
            <th data-col="max_ns" class="num">Max (ns)</th>
            <th data-col="delta_ratio" class="num">Delta (B/C)</th>
            <th>Tags</th>
          </tr>
        </thead>
        <tbody id="case-tbody"></tbody>
      </table>
    </div>
  </section>
  <section class="card" id="ledger-section" style="display:none">
    <h2>Karpathy Optimization Ledger (KEEP &amp; REVERT)</h2>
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
  populateSelect("f-crate", uniq(rows.map(function(r) {{ return r.crate; }})));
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
      if (fc && r.crate !== fc) return false;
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
      const pills = (r.tags || []).map(function(t) {{ return '<span class="pill">' + escHtml(t) + '</span>'; }}).join("");
      const delta = r.delta_ratio != null ? r.delta_ratio.toFixed(2) + "x" : "-";
      htmlStr += "<tr>"
        + "<td>" + escHtml(r.case) + "</td>"
        + "<td>" + escHtml(r.crate) + "</td>"
        + "<td>" + escHtml(r.family) + "</td>"
        + "<td>" + escHtml(r.op) + "</td>"
        + '<td class="num">' + (r.size != null ? escHtml(r.size) : "-") + "</td>"
        + "<td>" + escHtml(r.role) + "</td>"
        + '<td class="num">' + r.median_ns.toFixed(2) + "</td>"
        + '<td class="num">' + r.min_ns.toFixed(2) + "</td>"
        + '<td class="num">' + r.max_ns.toFixed(2) + "</td>"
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
      const cls = r.decision === "KEEP" ? "keep" : (r.decision === "REVERT" ? "revert" : "");
      lhtml += "<tr>"
        + "<td>" + escHtml(r.iter) + "</td>"
        + "<td>" + escHtml(r.hyp_id) + "</td>"
        + "<td>" + escHtml(r.bead_id) + "</td>"
        + '<td><span class="pill ' + cls + '">' + escHtml(r.decision) + "</span></td>"
        + "<td>" + escHtml(r.primary_case) + "</td>"
        + '<td class="num">' + Number(r.before_ns || 0).toFixed(2) + "</td>"
        + '<td class="num">' + Number(r.after_ns || 0).toFixed(2) + "</td>"
        + '<td class="num">' + Number(r.speedup_ratio || 1).toFixed(3) + "x</td>"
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
        help="Optional Karpathy results-*.tsv ledger file or directory (repeatable)",
    )
    parser.add_argument(
        "--profile-dir",
        default="",
        help="Optional profiler output directory containing sanitized top-symbols.tsv summaries",
    )
    parser.add_argument(
        "--tags-root",
        default="",
        help="Optional repository root for crates/*/verification/metadata/bench-tags.json",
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
    baseline_path = Path(args.baseline)
    if not baseline_path.exists():
        sys.stderr.write(f"error: baseline path not found: {baseline_path}\n")
        return 2

    if args.tags_root:
        tags_root: Path | None = Path(args.tags_root)
    else:
        script_root = Path(__file__).resolve().parent.parent
        tags_root = script_root if (script_root / "crates").is_dir() else None

    tags_index = load_bench_tags(tags_root)
    baseline_rows = load_native_csv_dir(baseline_path, tags_index)
    if not baseline_rows:
        sys.stderr.write(f"error: no native benchmark CSV rows found under {baseline_path}\n")
        return 2

    candidate_rows: dict[str, dict[str, Any]] = {}
    if args.candidate:
        cand_path = Path(args.candidate)
        if not cand_path.exists():
            sys.stderr.write(f"error: candidate path not found: {cand_path}\n")
            return 2
        candidate_rows = load_native_csv_dir(cand_path, tags_index)

    alloc_rows = load_alloc_inputs(args.alloc_input)
    results_rows = load_results_tsvs(args.results_tsv)

    svg_dir = Path(args.svg_dir)
    html_dir = Path(args.html_dir)
    svg_dir.mkdir(parents=True, exist_ok=True)
    html_dir.mkdir(parents=True, exist_ok=True)

    profile_dir = Path(args.profile_dir) if args.profile_dir else None
    profile_links = discover_profile_summaries(profile_dir, html_dir)

    display_rows = dict(baseline_rows)
    display_rows.update(candidate_rows)

    svgs = {
        "scaling-curves.svg": render_scaling_curves_svg(display_rows),
        "speedup-ratios.svg": render_speedup_ratios_svg(display_rows, results_rows),
        "alloc-scaling.svg": render_alloc_scaling_svg(alloc_rows),
        "opt-deltas.svg": render_opt_deltas_svg(baseline_rows, candidate_rows, results_rows),
    }

    for filename in sorted(svgs.keys()):
        (svg_dir / filename).write_text(svgs[filename], encoding="utf-8", newline="\n")

    html_content = render_html_dashboard(
        baseline_rows=baseline_rows,
        candidate_rows=candidate_rows,
        alloc_rows=alloc_rows,
        results_rows=results_rows,
        profile_links=profile_links,
        svgs=svgs,
    )
    (html_dir / "index.html").write_text(html_content, encoding="utf-8", newline="\n")

    sys.stdout.write(
        f"bench-visualize: wrote {len(svgs)} SVGs to {svg_dir} and index.html to {html_dir} "
        f"({len(baseline_rows)} baseline rows, {len(candidate_rows)} candidate rows, "
        f"{len(alloc_rows)} alloc rows, {len(results_rows)} ledger rows)\n"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
