//! Executable benchmark case inventory.
//!
//! Benchmark case names are composed at run time (`format!("ordered.{name}.
//! frost_count")`), so source literals cannot enumerate them. Instead each
//! benchmark target is run with `FROST_BENCH_LIST=1`, which prints one
//! `case<TAB>name<TAB>timing` line per measured case and skips timing. The
//! sidecar `verification/metadata/bench-inventory.json` registers every exact
//! measured name with structural metadata; `compare` enforces an exact
//! two-way match (no new case, no stale entry, same timing).

use crate::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub(crate) const SIDECAR_PATH: &str = "verification/metadata/bench-inventory.json";
pub(crate) const SIDECAR_SCHEMA: &str = "frost-bench-inventory/1";
pub(crate) const TAGS_SIDECAR_PATH: &str = "verification/metadata/bench-tags.json";
pub(crate) const TAGS_SIDECAR_SCHEMA: &str = "frost-bench-tags/1";
const TAG_ENTRY_FIELDS: [&str; 9] = [
    "name", "family", "crate", "op", "size", "role", "hit_rate", "tier", "tags",
];
const TAG_ROLES: [&str; 2] = ["frost", "control"];
const TAG_TIERS: [&str; 4] = ["default", "scaling", "cold", "guardrail"];
const ENTRY_FIELDS: [&str; 12] = [
    "name",
    "timing",
    "status",
    "tags",
    "features",
    "scenario",
    "control",
    "area",
    "provenance",
    "seed",
    "cost",
    "contracts",
];
const CONTROL_MARKERS: [&str; 4] = ["std", "native", "btree", "raw"];

/// One executed case from a listing: exact name, timing kind, and optional
/// runtime typed metadata emitted under `FROST_BENCH_LIST_META=1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Executed {
    pub(crate) name: String,
    pub(crate) timing: String,
    pub(crate) meta: Option<Json>,
}

/// Parse `FROST_BENCH_LIST=1` output. Non-case lines (the CSV header and
/// diagnostics) are ignored; a malformed case line, an unknown timing, a
/// duplicate name, malformed optional metadata JSON, or an empty inventory is an error.
pub(crate) fn parse_listing(text: &str, timings: &[&str]) -> Result<Vec<Executed>, Vec<String>> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut executed = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let Some(rest) = line.strip_prefix("case\t") else {
            continue;
        };
        let fields: Vec<&str> = rest.split('\t').collect();
        let (name, timing, raw_meta) = match fields.as_slice() {
            [name, timing] => (*name, *timing, None),
            [name, timing, meta_json] => (*name, *timing, Some(*meta_json)),
            _ => {
                errors.push(format!(
                    "listing line {}: expected case<TAB>name<TAB>timing[<TAB>meta_json]",
                    index + 1
                ));
                continue;
            }
        };
        if name.is_empty() || name.contains(',') || name.contains(char::is_whitespace) {
            errors.push(format!(
                "listing line {}: malformed case name {name:?}",
                index + 1
            ));
            continue;
        }
        if !timings.contains(&timing) {
            errors.push(format!(
                "listing line {}: timing {timing:?} not in {timings:?}",
                index + 1
            ));
            continue;
        }
        let meta = if let Some(raw) = raw_meta {
            match Json::parse(raw) {
                Ok(parsed) if parsed.as_object().is_some() => Some(parsed),
                Ok(_) => {
                    errors.push(format!(
                        "listing line {}: metadata column must be a JSON object",
                        index + 1
                    ));
                    continue;
                }
                Err(err) => {
                    errors.push(format!(
                        "listing line {}: invalid metadata JSON: {err}",
                        index + 1
                    ));
                    continue;
                }
            }
        } else {
            None
        };
        if !seen.insert(name.to_string()) {
            errors.push(format!(
                "listing line {}: duplicate executed case {name}",
                index + 1
            ));
            continue;
        }
        executed.push(Executed {
            name: name.to_string(),
            timing: timing.to_string(),
            meta,
        });
    }
    if executed.is_empty() && errors.is_empty() {
        errors.push("listing contains no case lines (was FROST_BENCH_LIST set?)".to_string());
    }
    if errors.is_empty() {
        Ok(executed)
    } else {
        Err(errors)
    }
}

pub(crate) fn load_sidecar(root: &Path) -> Result<Json, String> {
    let path = root.join(SIDECAR_PATH);
    let text = fs::read_to_string(&path).map_err(|e| format!("{SIDECAR_PATH}: {e}"))?;
    Json::parse(&text)
}

fn entries<'a>(sidecar: &'a Json, target: &str) -> &'a [Json] {
    sidecar
        .get("targets")
        .and_then(|t| t.get(target))
        .and_then(Json::as_array)
        .unwrap_or_default()
}

/// Structural validation of the sidecar against the registered benchmark
/// targets: every target has a non-empty section, no section is unregistered,
/// and every entry carries valid metadata. This does not prove the entries
/// match what the benchmarks execute; `compare` does that per target.
pub(crate) fn validate_sidecar(
    sidecar: &Json,
    bench_targets: &BTreeSet<String>,
    timings: &[&str],
    statuses: &[&str],
    tags: &[&str],
) -> Vec<String> {
    let mut errors = Vec::new();
    if sidecar.get("schema").and_then(Json::as_str) != Some(SIDECAR_SCHEMA) {
        errors.push(format!("bench inventory schema must be {SIDECAR_SCHEMA:?}"));
    }
    if sidecar.as_object().is_none_or(|fields| {
        fields
            .iter()
            .any(|(key, _)| !["schema", "targets"].contains(&key.as_str()))
    }) {
        errors.push("bench inventory: invalid root object".to_string());
    }
    if sidecar.get("targets").and_then(Json::as_object).is_none() {
        errors.push("bench inventory: targets must be an object".into());
    }
    let sections = sidecar
        .get("targets")
        .and_then(Json::as_object)
        .unwrap_or_default();
    for (target, _) in sections {
        if !bench_targets.contains(target) {
            errors.push(format!(
                "bench inventory: {target} is not a registered benchmark target"
            ));
        }
    }
    for target in bench_targets {
        let list = entries(sidecar, target);
        if list.is_empty() {
            errors.push(format!(
                "bench inventory: {target} has no registered measured cases"
            ));
        }
        let mut names = BTreeSet::new();
        for entry in list {
            let name = entry
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("<missing name>");
            let label = format!("bench inventory {target} {name}");
            for (key, _) in entry.as_object().unwrap_or_default() {
                if !ENTRY_FIELDS.contains(&key.as_str()) {
                    errors.push(format!("{label}: unknown field {key:?}"));
                }
            }
            for field in ENTRY_FIELDS {
                if entry.get(field).is_none() {
                    errors.push(format!("{label}: missing field {field:?}"));
                }
            }
            if entry.as_object().is_none()
                || entry
                    .get("name")
                    .and_then(Json::as_str)
                    .is_none_or(|s| s.trim().is_empty())
                || !names.insert(name.to_string())
            {
                errors.push(format!("{label}: empty or duplicate name"));
            }
            if !entry
                .get("timing")
                .and_then(Json::as_str)
                .is_some_and(|t| timings.contains(&t))
            {
                errors.push(format!("{label}: timing must be one of {timings:?}"));
            }
            if !entry
                .get("status")
                .and_then(Json::as_str)
                .is_some_and(|s| statuses.contains(&s))
            {
                errors.push(format!("{label}: status must be one of {statuses:?}"));
            }
            match entry.get("tags").and_then(Json::as_array) {
                Some(list) if !list.is_empty() => {
                    for tag in list {
                        if !tag.as_str().is_some_and(|t| tags.contains(&t)) {
                            errors.push(format!(
                                "{label}: tag {tag:?} not in the controlled vocabulary"
                            ));
                        }
                    }
                }
                _ => errors.push(format!("{label}: tags must be a non-empty array")),
            }
            match entry.get("features") {
                Some(Json::Str(inherit)) if inherit == "inherit" => {}
                Some(Json::Array(list))
                    if list
                        .iter()
                        .all(|f| f.as_str().is_some_and(|s| !s.trim().is_empty())) => {}
                _ => errors.push(format!(
                    "{label}: features must be an array of strings or \"inherit\""
                )),
            }
            if entry
                .get("scenario")
                .and_then(Json::as_str)
                .is_none_or(|s| s.len() < 10)
            {
                errors.push(format!(
                    "{label}: scenario must describe the case (10+ chars)"
                ));
            }
            if !entry
                .get("area")
                .and_then(Json::as_str)
                .is_some_and(|a| crate::AREAS.contains(&a))
            {
                errors.push(format!("{label}: invalid area"));
            }
            if !entry
                .get("seed")
                .and_then(Json::as_str)
                .is_some_and(|s| crate::SEEDS.contains(&s))
            {
                errors.push(format!("{label}: invalid seed"));
            }
            if entry.get("cost").and_then(Json::as_str) != Some("timed") {
                errors.push(format!("{label}: cost must be timed"));
            }
            if entry
                .get("provenance")
                .and_then(Json::as_str)
                .is_none_or(|s| s.trim().is_empty())
            {
                errors.push(format!("{label}: missing provenance"));
            }
            if !entry
                .get("contracts")
                .and_then(Json::as_array)
                .is_some_and(|a| a.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())))
            {
                errors.push(format!("{label}: contracts must be an array of strings"));
            }
            if let Some(control) = entry.get("control").and_then(Json::as_str) {
                if control.starts_with("unreviewed:")
                    && (control.trim() == "unreviewed:"
                        || entry.get("status").and_then(Json::as_str) != Some("unreviewed"))
                {
                    errors.push(format!(
                        "{label}: unresolved control requires a reason and unreviewed status"
                    ));
                }
                if control != "none"
                    && !control.starts_with("unreviewed: ")
                    && !list.iter().any(|candidate| {
                        candidate.get("name").and_then(Json::as_str) == Some(control)
                    })
                {
                    errors.push(format!("{label}: control does not name a sibling"));
                }
            }
            if entry
                .get("control")
                .and_then(Json::as_str)
                .is_none_or(str::is_empty)
            {
                errors.push(format!(
                    "{label}: control must name the native control case or \"none\""
                ));
            }
        }
    }
    errors
}

/// Exact two-way comparison of an executed listing with the sidecar section
/// of `target`: every executed case must be registered by exact name with the
/// same timing, and every registered case must have been executed.
pub(crate) fn compare(sidecar: &Json, target: &str, executed: &[Executed]) -> Vec<String> {
    let mut errors = Vec::new();
    let registered: BTreeMap<&str, &str> = entries(sidecar, target)
        .iter()
        .filter_map(|e| Some((e.get("name")?.as_str()?, e.get("timing")?.as_str()?)))
        .collect();
    let mut seen = BTreeSet::new();
    for case in executed {
        seen.insert(case.name.as_str());
        match registered.get(case.name.as_str()) {
            None => errors.push(format!(
                "executed benchmark case {} is not registered in {SIDECAR_PATH} for {target}",
                case.name
            )),
            Some(timing) if *timing != case.timing => errors.push(format!(
                "executed benchmark case {} has timing {} but is registered as {timing}",
                case.name, case.timing
            )),
            Some(_) => {}
        }
    }
    for name in registered.keys() {
        if !seen.contains(name) {
            errors.push(format!(
                "registered benchmark case {name} for {target} was not executed (stale entry)"
            ));
        }
    }
    errors
}

/// Derive structural metadata for a measured name from its dot-separated
/// segments. The result is honest scaffolding (`unreviewed`): tags come from
/// the family segment and native-control markers, the scenario names the
/// dataset and operation, and the control is a sibling case carrying a
/// native-control marker, or "none".
pub(crate) fn derive_entry(name: &str, timing: &str, target: &str, all_names: &[String]) -> Json {
    let segments: Vec<&str> = name.split('.').collect();
    let family = segments.first().copied().unwrap_or("");
    let operation = segments.last().copied().unwrap_or("");
    let mut tags: Vec<&str> = vec!["benchmark", "unreviewed"];
    let family_tag = match family {
        "ordered" | "btree" => Some("ordered"),
        "hash" => Some("hash"),
        "dense" => Some("bitmap"),
        "roaring" => Some("roaring"),
        "adaptive" => Some("adaptive"),
        "snapshot" => Some("snapshot"),
        "u32" | "u64" | "i64" | "user_id" => Some("integer"),
        _ => None,
    };
    if let Some(tag) = family_tag {
        tags.push(tag);
    }
    if target.contains("integer") && !tags.contains(&"integer") {
        tags.push("integer");
    }
    if is_control(name) {
        tags.push("native-control");
    }
    let dataset = if segments.len() > 2 {
        segments[1..segments.len() - 1].join(".")
    } else {
        String::new()
    };
    let scenario = if dataset.is_empty() {
        format!("family {family}; operation {operation}")
    } else {
        format!("family {family}; dataset {dataset}; operation {operation}")
    };
    let control = if is_reviewed_native(name, target) {
        "none".to_string()
    } else {
        control_for(name, target, all_names)
            .unwrap_or_else(|| "unreviewed: no equivalent native control established".to_string())
    };
    Json::Object(vec![
        ("name".to_string(), Json::Str(name.to_string())),
        ("timing".to_string(), Json::Str(timing.to_string())),
        ("status".to_string(), Json::Str("unreviewed".to_string())),
        (
            "tags".to_string(),
            Json::Array(tags.into_iter().map(|t| Json::Str(t.to_string())).collect()),
        ),
        ("features".to_string(), Json::Str("inherit".to_string())),
        ("scenario".to_string(), Json::Str(scenario)),
        ("control".to_string(), Json::Str(control)),
        (
            "area".to_string(),
            Json::Str(
                if target.contains("integer") || target.contains("elias_fano") {
                    "integer"
                } else if target.contains("interval") || target.contains("lpm") {
                    "interval"
                } else if target.contains("mphf") {
                    "mphf"
                } else if target.contains("filter") {
                    "filter"
                } else if target.contains("prefix") {
                    "trie"
                } else if target.contains("snapshot") {
                    "concurrent"
                } else if target.contains("adaptive") {
                    "adaptive"
                } else {
                    "family"
                }
                .to_string(),
            ),
        ),
        (
            "provenance".to_string(),
            Json::Str("discovery:bench-list".to_string()),
        ),
        (
            "seed".to_string(),
            Json::Str(
                if name.contains("factory_") {
                    "factory"
                } else {
                    "unreviewed"
                }
                .to_string(),
            ),
        ),
        ("cost".to_string(), Json::Str("timed".to_string())),
        ("contracts".to_string(), Json::Array(Vec::new())),
    ])
}

fn is_control(name: &str) -> bool {
    name.split('.')
        .any(|segment| CONTROL_MARKERS.iter().any(|m| segment.contains(m)))
}

fn is_reviewed_native(name: &str, target: &str) -> bool {
    let (prefix, op) = name.rsplit_once('.').unwrap_or(("", ""));
    (target == "benches/ordered_sets.rs" && ["std_count", "std_subset"].contains(&op))
        || (target == "benches/integer_sets.rs"
            && name.contains("factory_")
            && prefix.rsplit('.').next() == Some("btree")
            && ["intersection_count", "intersection_materialize"].contains(&op))
}

/// Only map operations whose native operation is explicitly equivalent.
fn control_for(name: &str, target: &str, all_names: &[String]) -> Option<String> {
    let (prefix, operation) = name.rsplit_once('.')?;
    let candidate = match (target, operation) {
        ("benches/ordered_sets.rs", "frost_count") => format!("{prefix}.std_count"),
        ("benches/ordered_sets.rs", "frost_subset") => format!("{prefix}.std_subset"),
        ("benches/integer_sets.rs", "intersection_count" | "intersection_materialize")
            if name.contains("factory_") =>
        {
            let (dataset, profile) = prefix.rsplit_once('.')?;
            if ![
                "auto",
                "sorted",
                "dense",
                "roaring",
                "chunked",
                "frozen_ordered",
            ]
            .contains(&profile)
                && !profile.starts_with("mixed_")
            {
                return None;
            }
            format!("{dataset}.btree.{operation}")
        }
        _ => return None,
    };
    all_names.iter().find(|other| **other == candidate).cloned()
}

/// Add unreviewed entries for executed cases missing from the sidecar section
/// of `target`, creating the sidecar when absent. Existing entries are kept.
pub(crate) fn scaffold(root: &Path, target: &str, executed: &[Executed]) -> Result<usize, String> {
    let path = root.join(SIDECAR_PATH);
    let mut sidecar = match fs::read_to_string(&path) {
        Ok(text) => Json::parse(&text)?,
        Err(_) => Json::Object(vec![
            ("schema".to_string(), Json::Str(SIDECAR_SCHEMA.to_string())),
            ("targets".to_string(), Json::Object(Vec::new())),
        ]),
    };
    let existing: BTreeSet<String> = entries(&sidecar, target)
        .iter()
        .filter_map(|e| e.get("name").and_then(Json::as_str).map(str::to_string))
        .collect();
    let all_names: Vec<String> = executed.iter().map(|e| e.name.clone()).collect();
    let new_entries: Vec<Json> = executed
        .iter()
        .filter(|e| !existing.contains(&e.name))
        .map(|e| derive_entry(&e.name, &e.timing, target, &all_names))
        .collect();
    let added = new_entries.len();
    let Json::Object(fields) = &mut sidecar else {
        return Err("bench inventory root must be an object".to_string());
    };
    if !fields
        .iter()
        .any(|(k, v)| k == "targets" && matches!(v, Json::Object(_)))
    {
        fields.retain(|(k, _)| k != "targets");
        fields.push(("targets".to_string(), Json::Object(Vec::new())));
    }
    let Some((_, Json::Object(targets))) = fields.iter_mut().find(|(k, _)| k == "targets") else {
        unreachable!("targets object ensured above")
    };
    match targets.iter_mut().find(|(k, _)| k == target) {
        Some((_, Json::Array(list))) => list.extend(new_entries),
        Some(_) => return Err(format!("bench inventory section {target} must be an array")),
        None => targets.push((target.to_string(), Json::Array(new_entries))),
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, sidecar.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(added)
}

pub(crate) fn load_tags_sidecar(root: &Path) -> Result<Json, String> {
    let path = root.join(TAGS_SIDECAR_PATH);
    let text = fs::read_to_string(&path).map_err(|e| format!("{TAGS_SIDECAR_PATH}: {e}"))?;
    Json::parse(&text)
}

fn parse_size_from_segments(segs: &[&str]) -> Option<usize> {
    for &seg in segs {
        if let Some(rest) = seg.strip_prefix('n')
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && let Ok(val) = rest.parse::<usize>()
        {
            return Some(val);
        }
        if let Some(pos) = seg.find(";n=") {
            let after = &seg[pos + 3..];
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty()
                && let Ok(val) = digits.parse::<usize>()
            {
                return Some(val);
            }
        }
        if !seg.is_empty()
            && seg.bytes().all(|b| b.is_ascii_digit())
            && let Ok(val) = seg.parse::<usize>()
        {
            return Some(val);
        }
    }
    for &seg in segs {
        if seg == "urn8k"
            || seg == "gap16"
            || seg == "gap256"
            || seg == "seam"
            || seg == "clustered"
        {
            return Some(8_192);
        }
        if seg == "cyclic_n64" {
            return Some(64);
        }
        if seg.ends_with("_256k") {
            return Some(262_144);
        }
        if seg.ends_with("_1m") {
            return Some(1_048_576);
        }
        for known in [1_048_576, 262_144, 65_536, 16_384, 4_096, 1_024, 128] {
            if seg.contains(&known.to_string()) {
                return Some(known);
            }
        }
    }
    None
}

fn is_control_segment(seg: &str) -> bool {
    matches!(
        seg,
        "std"
            | "btree"
            | "btree_set"
            | "btree_map"
            | "btree_bag"
            | "btree_bimap"
            | "btree_multimap"
            | "btree_interval_set"
            | "btree_interval_map"
            | "btree_cyclic_control"
            | "sorted_spans_control"
            | "sorted_vec"
            | "sorted_positions"
            | "std_hash_set"
            | "std_hash_map"
            | "std_hash_by_len"
            | "native_sorted"
            | "native_frozen_map"
            | "native_roaring"
            | "raw_arc_swap_guard"
            | "raw_arc_swap_owned"
            | "imbl_ord"
            | "imbl_hash"
            | "imbl_hash_rapid"
    ) || seg.starts_with("std_")
        || seg.starts_with("native_")
        || seg.starts_with("raw_")
        || seg.ends_with("_control")
}

/// Deterministically derive a `frost-bench-tags/1` entry for one case name.
/// Mirrors `frost_test_support::bench::derive_case_meta` identically.
pub(crate) fn derive_tag_entry(package: &str, name: &str) -> Json {
    let segs: Vec<&str> = name.split('.').collect();
    let first = segs.first().copied().unwrap_or("");
    let second = segs.get(1).copied().unwrap_or("");

    let family = match first {
        "normal" | "scaling" if !second.is_empty() => second.to_string(),
        "interval_idx" if !second.is_empty() => second.to_string(),
        "integer" if second == "ranked" => "ranked".to_string(),
        "interval" if second == "packed" => "packed_interval".to_string(),
        "btree" | "btree_map" | "sorted_vec" | "sorted_positions" => {
            if second.starts_with("gap")
                || second.starts_with("seam")
                || second.starts_with("clustered")
            {
                if first == "btree_map" {
                    "ef_map".to_string()
                } else {
                    "ef".to_string()
                }
            } else if first == "sorted_positions" {
                "rank_select".to_string()
            } else if package == "frost-stored"
                && segs
                    .get(2)
                    .is_some_and(|s| *s == "pop_first_drain" || s.starts_with("extend_interleaved"))
            {
                "adaptive".to_string()
            } else {
                "ordered".to_string()
            }
        }
        "u32" | "u64" | "i64" | "user_id" | "million_even" | "small_run32" => {
            "integer_set".to_string()
        }
        other => other.to_string(),
    };

    let op = if segs.len() >= 2
        && segs[segs.len() - 2] == "lookup"
        && segs[segs.len() - 1].starts_with("hit_")
    {
        "lookup".to_string()
    } else {
        let last = segs.last().copied().unwrap_or("op");
        let stripped = last
            .strip_prefix("frost_")
            .or_else(|| last.strip_prefix("std_"))
            .or_else(|| last.strip_prefix("native_"))
            .or_else(|| last.strip_prefix("raw_"))
            .filter(|s| !s.is_empty())
            .unwrap_or(last);
        let normalized = stripped
            .strip_prefix("extend_interleaved_")
            .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            .map_or(stripped, |_| "extend_interleaved");
        normalized.to_string()
    };

    let size = parse_size_from_segments(&segs);
    let hit_rate = segs.iter().find_map(|seg| {
        seg.strip_prefix("hit_")
            .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|rest| rest.parse::<usize>().ok())
    });

    let role = if segs.iter().any(|s| is_control_segment(s)) {
        "control"
    } else {
        "frost"
    };

    let tier = if first == "scaling" {
        "scaling"
    } else if op == "cold_get" {
        "cold"
    } else if op == "contained_in" || op == "containing" {
        "guardrail"
    } else {
        "default"
    };

    let mut tag_set = BTreeSet::new();
    tag_set.insert(tier.to_string());
    tag_set.insert(role.to_string());
    if !family.is_empty() {
        tag_set.insert(family.clone());
    }
    if first == "normal" {
        tag_set.insert("normal".to_string());
    }
    if first == "scaling" {
        tag_set.insert("scaling".to_string());
    }
    if op == "cold_get" {
        tag_set.insert("cold".to_string());
    }
    if op == "contained_in" || op == "containing" {
        tag_set.insert("guardrail".to_string());
    }
    if matches!(size, Some(64 | 256 | 1_024 | 4_096 | 16_384 | 65_536)) {
        tag_set.insert("pow2_scaling".to_string());
    }
    if matches!(size, Some(1_000 | 4_095 | 4_097 | 10_000 | 50_000)) {
        tag_set.insert("non_pow2".to_string());
    }
    if family.ends_with("_str") || name.contains(".str.") {
        tag_set.insert("string_key".to_string());
    }
    if matches!(package, "frost-mphf" | "frost-filter" | "frost-trie")
        || matches!(family.as_str(), "ef" | "ef_map" | "rank_select" | "lpm")
    {
        tag_set.insert("exotic".to_string());
    }
    if family.contains("ordered") || family.contains("bimap") {
        tag_set.insert("ordered".to_string());
    }
    if family.contains("hash") {
        tag_set.insert("hash".to_string());
    }
    if package == "frost-interval" {
        tag_set.insert("interval".to_string());
    }
    if package == "frost-integer" {
        tag_set.insert("integer".to_string());
    }

    Json::Object(vec![
        ("name".to_string(), Json::Str(name.to_string())),
        ("family".to_string(), Json::Str(family)),
        ("crate".to_string(), Json::Str(package.to_string())),
        ("op".to_string(), Json::Str(op)),
        (
            "size".to_string(),
            size.map_or(Json::Null, |n| Json::Int(i64::try_from(n).unwrap_or(0))),
        ),
        ("role".to_string(), Json::Str(role.to_string())),
        (
            "hit_rate".to_string(),
            hit_rate.map_or(Json::Null, |h| Json::Int(i64::try_from(h).unwrap_or(0))),
        ),
        ("tier".to_string(), Json::Str(tier.to_string())),
        (
            "tags".to_string(),
            Json::Array(tag_set.into_iter().map(Json::Str).collect()),
        ),
    ])
}

/// Generate a complete `frost-bench-tags/1` companion file from an existing
/// package `bench-inventory.json`.
pub(crate) fn build_tags_sidecar(package: &str, inventory_sidecar: &Json) -> Result<Json, String> {
    let Some(targets) = inventory_sidecar.get("targets").and_then(Json::as_object) else {
        return Err(format!("{SIDECAR_PATH}: targets must be an object"));
    };
    let mut out_targets = Vec::with_capacity(targets.len());
    for (target, list) in targets {
        let Some(arr) = list.as_array() else {
            return Err(format!("{SIDECAR_PATH}: target {target} must be an array"));
        };
        let mut tag_entries = Vec::with_capacity(arr.len());
        for entry in arr {
            let Some(name) = entry.get("name").and_then(Json::as_str) else {
                return Err(format!(
                    "{SIDECAR_PATH}: target {target} entry missing name"
                ));
            };
            tag_entries.push(derive_tag_entry(package, name));
        }
        out_targets.push((target.clone(), Json::Array(tag_entries)));
    }
    Ok(Json::Object(vec![
        (
            "schema".to_string(),
            Json::Str(TAGS_SIDECAR_SCHEMA.to_string()),
        ),
        ("package".to_string(), Json::Str(package.to_string())),
        ("targets".to_string(), Json::Object(out_targets)),
    ]))
}

/// Write `<root>/verification/metadata/bench-tags.json` derived from
/// `<root>/verification/metadata/bench-inventory.json`.
pub(crate) fn sync_tags_sidecar(root: &Path, package: &str) -> Result<usize, String> {
    let inventory_sidecar = load_sidecar(root)?;
    let tags_sidecar = build_tags_sidecar(package, &inventory_sidecar)?;
    let total = tags_sidecar
        .get("targets")
        .and_then(Json::as_object)
        .map_or(0, |targets| {
            targets
                .iter()
                .map(|(_, v)| v.as_array().map_or(0, <[Json]>::len))
                .sum()
        });
    let path = root.join(TAGS_SIDECAR_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, tags_sidecar.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(total)
}

fn is_valid_tag_token(tag: &str) -> bool {
    !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Validate `bench-tags.json` structure and exact two-way parity against
/// `bench-inventory.json` for `package`.
pub(crate) fn validate_tags_sidecar(
    tags_sidecar: &Json,
    inventory_sidecar: &Json,
    package: &str,
) -> Vec<String> {
    let mut errors = Vec::new();
    if tags_sidecar.get("schema").and_then(Json::as_str) != Some(TAGS_SIDECAR_SCHEMA) {
        errors.push(format!("bench tags schema must be {TAGS_SIDECAR_SCHEMA:?}"));
    }
    if tags_sidecar.get("package").and_then(Json::as_str) != Some(package) {
        errors.push(format!("bench tags package must be {package:?}"));
    }
    if tags_sidecar.as_object().is_none_or(|fields| {
        fields
            .iter()
            .any(|(key, _)| !["schema", "package", "targets"].contains(&key.as_str()))
    }) {
        errors.push("bench tags: invalid root object".to_string());
    }
    let Some(tag_targets) = tags_sidecar.get("targets").and_then(Json::as_object) else {
        errors.push("bench tags: targets must be an object".to_string());
        return errors;
    };
    let inv_targets = inventory_sidecar
        .get("targets")
        .and_then(Json::as_object)
        .unwrap_or_default();

    let inv_target_names: BTreeSet<&str> = inv_targets.iter().map(|(k, _)| k.as_str()).collect();
    let tag_target_names: BTreeSet<&str> = tag_targets.iter().map(|(k, _)| k.as_str()).collect();
    for target in &inv_target_names {
        if !tag_target_names.contains(target) {
            errors.push(format!(
                "bench tags: missing target {target} registered in {SIDECAR_PATH}"
            ));
        }
    }
    for target in &tag_target_names {
        if !inv_target_names.contains(target) {
            errors.push(format!(
                "bench tags: extra target {target} not registered in {SIDECAR_PATH}"
            ));
        }
    }

    for (target, inv_list) in inv_targets {
        let expected_names: BTreeSet<&str> = inv_list
            .as_array()
            .unwrap_or_default()
            .iter()
            .filter_map(|e| e.get("name").and_then(Json::as_str))
            .collect();
        let Some(raw_target) = tags_sidecar.get("targets").and_then(|t| t.get(target)) else {
            continue;
        };
        let Some(tag_list) = raw_target.as_array() else {
            errors.push(format!("bench tags {target}: target section must be an array"));
            continue;
        };
        let mut seen = BTreeSet::new();
        for entry in tag_list {
            let name = entry
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("<missing name>");
            let label = format!("bench tags {target} {name}");
            for (key, _) in entry.as_object().unwrap_or_default() {
                if !TAG_ENTRY_FIELDS.contains(&key.as_str()) {
                    errors.push(format!("{label}: unknown field {key:?}"));
                }
            }
            for field in TAG_ENTRY_FIELDS {
                if entry.get(field).is_none() {
                    errors.push(format!("{label}: missing field {field:?}"));
                }
            }
            if entry
                .get("name")
                .and_then(Json::as_str)
                .is_none_or(|s| s.trim().is_empty())
                || !seen.insert(name)
            {
                errors.push(format!("{label}: empty or duplicate name"));
            }
            if entry
                .get("family")
                .and_then(Json::as_str)
                .is_none_or(|s| !is_valid_tag_token(s))
            {
                errors.push(format!("{label}: invalid family"));
            }
            if entry.get("crate").and_then(Json::as_str) != Some(package) {
                errors.push(format!("{label}: crate must equal {package:?}"));
            }
            if entry
                .get("op")
                .and_then(Json::as_str)
                .is_none_or(|s| !is_valid_tag_token(s))
            {
                errors.push(format!("{label}: invalid op"));
            }
            match entry.get("size") {
                Some(Json::Null) => {}
                Some(Json::Int(n)) if *n >= 0 => {}
                _ => errors.push(format!(
                    "{label}: size must be null or non-negative integer"
                )),
            }
            if !entry
                .get("role")
                .and_then(Json::as_str)
                .is_some_and(|r| TAG_ROLES.contains(&r))
            {
                errors.push(format!("{label}: role must be one of {TAG_ROLES:?}"));
            }
            match entry.get("hit_rate") {
                Some(Json::Null) => {}
                Some(Json::Int(h)) if (0..=100).contains(h) => {}
                _ => errors.push(format!("{label}: hit_rate must be null or integer 0..=100")),
            }
            if !entry
                .get("tier")
                .and_then(Json::as_str)
                .is_some_and(|t| TAG_TIERS.contains(&t))
            {
                errors.push(format!("{label}: tier must be one of {TAG_TIERS:?}"));
            }
            match entry.get("tags").and_then(Json::as_array) {
                Some(list) if !list.is_empty() => {
                    for tag in list {
                        if !tag.as_str().is_some_and(is_valid_tag_token) {
                            errors.push(format!("{label}: invalid tag token {tag:?}"));
                        }
                    }
                }
                _ => errors.push(format!("{label}: tags must be a non-empty array")),
            }
            if !expected_names.contains(name) {
                errors.push(format!(
                    "{label}: case is not registered in {SIDECAR_PATH} for {target}"
                ));
            }
        }
        for name in &expected_names {
            if !seen.contains(name) {
                errors.push(format!(
                    "bench tags {target}: missing case {name} registered in {SIDECAR_PATH}"
                ));
            }
        }
    }
    errors
}

/// Validate typed fields of a runtime metadata JSON object and extract its
/// string tag set without silently discarding non-string tag elements.
fn extract_strict_tags<'a>(
    entry: &'a Json,
    label: &str,
    errors: &mut Vec<String>,
) -> Option<BTreeSet<&'a str>> {
    let Some(raw_tags) = entry.get("tags") else {
        errors.push(format!("{label}: missing required field \"tags\""));
        return None;
    };
    let Some(arr) = raw_tags.as_array() else {
        errors.push(format!("{label}: field \"tags\" must be a JSON array"));
        return None;
    };
    let mut out = BTreeSet::new();
    let mut bad = false;
    for (idx, item) in arr.iter().enumerate() {
        match item.as_str() {
            Some(s) if !s.is_empty() => {
                out.insert(s);
            }
            _ => {
                errors.push(format!(
                    "{label}: field \"tags\"[{idx}] must be a non-empty string (got {item:?})"
                ));
                bad = true;
            }
        }
    }
    if bad { None } else { Some(out) }
}

/// Validate required field types on a runtime 4th-column metadata object.
fn validate_runtime_meta(
    meta: &Json,
    target: &str,
    case_name: &str,
    errors: &mut Vec<String>,
) -> bool {
    let label = format!("bench runtime metadata {target} {case_name}");
    let mut ok = true;
    for field in ["family", "crate", "op", "role", "tier"] {
        match meta.get(field).and_then(Json::as_str) {
            Some(s) if !s.is_empty() => {}
            other => {
                errors.push(format!(
                    "{label}: field {field:?} must be a non-empty string (got {other:?})"
                ));
                ok = false;
            }
        }
    }
    for field in ["size", "hit_rate"] {
        match meta.get(field) {
            Some(Json::Null | Json::Int(_)) => {}
            other => {
                errors.push(format!(
                    "{label}: field {field:?} must be an integer or null (got {other:?})"
                ));
                ok = false;
            }
        }
    }
    ok
}

/// Check exact two-way name AND typed-value parity between an executed listing
/// and `bench-tags.json` for `target`.
#[cfg(test)]
pub(crate) fn compare_tags(
    tags_sidecar: &Json,
    target: &str,
    executed: &[Executed],
) -> Vec<String> {
    compare_tags_with_options(tags_sidecar, target, executed, false)
}

/// Check exact two-way name AND typed-value parity between an executed listing
/// and `bench-tags.json` for `target`. When `require_runtime_meta` is `true`,
/// every executed row MUST supply a valid typed 4th-column metadata JSON object
/// (never falling back to name-derived defaults).
pub(crate) fn compare_tags_with_options(
    tags_sidecar: &Json,
    target: &str,
    executed: &[Executed],
    require_runtime_meta: bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    let package = tags_sidecar.get("package").and_then(Json::as_str);
    let Some(raw_target) = tags_sidecar.get("targets").and_then(|t| t.get(target)) else {
        errors.push(format!(
            "target {target} is not registered in {TAGS_SIDECAR_PATH}"
        ));
        return errors;
    };
    let Some(target_entries) = raw_target.as_array() else {
        errors.push(format!(
            "bench tags {target}: target section must be an array in {TAGS_SIDECAR_PATH}"
        ));
        return errors;
    };
    let mut registered: BTreeMap<&str, &Json> = BTreeMap::new();
    for entry in target_entries {
        if let Some(name) = entry.get("name").and_then(Json::as_str) {
            registered.insert(name, entry);
        }
    }
    let mut seen = BTreeSet::new();
    for case in executed {
        seen.insert(case.name.as_str());
        let Some(&reg_entry) = registered.get(case.name.as_str()) else {
            errors.push(format!(
                "executed benchmark case {} is not registered in {TAGS_SIDECAR_PATH} for {target}",
                case.name
            ));
            continue;
        };
        let derived;
        let expected_meta: Option<&Json> = if let Some(ref runtime_meta) = case.meta {
            let valid_fields = validate_runtime_meta(runtime_meta, target, &case.name, &mut errors);
            let exp_tags = extract_strict_tags(
                runtime_meta,
                &format!("bench runtime metadata {target} {}", case.name),
                &mut errors,
            );
            if valid_fields && exp_tags.is_some() {
                Some(runtime_meta)
            } else {
                None
            }
        } else if require_runtime_meta {
            errors.push(format!(
                "bench tags {target} {}: missing required runtime 4th metadata column (--require-runtime-tags)",
                case.name
            ));
            None
        } else if let Some(pkg) = package {
            derived = derive_tag_entry(pkg, &case.name);
            Some(&derived)
        } else {
            None
        };
        if let Some(expected) = expected_meta {
            for field in ["family", "crate", "op", "size", "role", "hit_rate", "tier"] {
                let reg_val = reg_entry.get(field);
                let exp_val = expected.get(field);
                if reg_val != exp_val {
                    errors.push(format!(
                        "bench tags {target} {}: field {field:?} drifted (checked-in={reg_val:?}, expected={exp_val:?})",
                        case.name
                    ));
                }
            }
            let reg_tags = extract_strict_tags(
                reg_entry,
                &format!("bench tags {target} {}", case.name),
                &mut errors,
            );
            let exp_tags = extract_strict_tags(
                expected,
                &format!("bench expected tags {target} {}", case.name),
                &mut errors,
            );
            if let (Some(reg_set), Some(exp_set)) = (reg_tags, exp_tags)
                && reg_set != exp_set
            {
                errors.push(format!(
                    "bench tags {target} {}: field \"tags\" drifted (checked-in={reg_set:?}, expected={exp_set:?})",
                    case.name
                ));
            }
        }
    }
    for name in registered.keys() {
        if !seen.contains(name) {
            errors.push(format!(
                "registered benchmark tag entry {name} for {target} was not executed (stale entry)"
            ));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMINGS: [&str; 3] = ["operation", "destructive-with-setup", "aggregate-readers"];
    const STATUSES: [&str; 2] = ["curated", "unreviewed"];
    const TAGS: [&str; 6] = [
        "benchmark",
        "unreviewed",
        "ordered",
        "native-control",
        "snapshot",
        "integer",
    ];

    fn listing() -> &'static str {
        "case,iterations\nnoise line\ncase\tordered.balanced.frost_count\toperation\ncase\tordered.balanced.std_count\toperation\ncase\tsnapshot.owned_load.1_readers.aggregate_ns_per_read\taggregate-readers\ncase\tsnapshot.raw_arc_swap_guard.1_readers.aggregate_ns_per_read\taggregate-readers\n"
    }

    fn sidecar_for(listing_text: &str, target: &str) -> Json {
        let executed = parse_listing(listing_text, &TIMINGS).unwrap();
        let names: Vec<String> = executed.iter().map(|e| e.name.clone()).collect();
        Json::Object(vec![
            ("schema".to_string(), Json::Str(SIDECAR_SCHEMA.to_string())),
            (
                "targets".to_string(),
                Json::Object(vec![(
                    target.to_string(),
                    Json::Array(
                        executed
                            .iter()
                            .map(|e| derive_entry(&e.name, &e.timing, target, &names))
                            .collect(),
                    ),
                )]),
            ),
        ])
    }

    #[test]
    fn listing_parser_rejects_empty_malformed_unknown_timing_and_duplicates() {
        assert!(
            parse_listing("case,iterations\n", &TIMINGS).unwrap_err()[0].contains("no case lines")
        );
        let errors = parse_listing("case\tonly_two_fields\ncase\ta b\toperation\ncase\tx\tguess\ncase\ty\toperation\ncase\ty\toperation\n", &TIMINGS).unwrap_err();
        assert_eq!(errors.len(), 4, "{errors:?}");
        assert!(errors[0].contains("expected case<TAB>name<TAB>timing"));
        assert!(errors[1].contains("malformed case name"));
        assert!(errors[2].contains("timing \"guess\""));
        assert!(errors[3].contains("duplicate executed case y"));
        let executed = parse_listing(listing(), &TIMINGS).unwrap();
        assert_eq!(executed.len(), 4);
        assert_eq!(executed[2].timing, "aggregate-readers");
    }

    #[test]
    fn derived_metadata_is_structural_and_names_controls() {
        let names = [
            "ordered.example.frost_subset",
            "ordered.example.frost_disjoint",
            "ordered.example.std_count",
            "ordered.example.std_subset",
        ]
        .map(str::to_string);
        let subset = derive_entry(&names[0], "operation", "benches/ordered_sets.rs", &names);
        assert_eq!(
            subset.get("control").and_then(Json::as_str),
            Some("ordered.example.std_subset")
        );
        let disjoint = derive_entry(&names[1], "operation", "benches/ordered_sets.rs", &names);
        assert_eq!(
            disjoint.get("control").and_then(Json::as_str),
            Some("unreviewed: no equivalent native control established")
        );
        let sidecar = sidecar_for(listing(), "benches/ordered_sets.rs");
        let list = entries(&sidecar, "benches/ordered_sets.rs");
        let frost = &list[0];
        assert_eq!(
            frost.get("control").unwrap().as_str(),
            Some("ordered.balanced.std_count")
        );
        assert_eq!(
            frost.get("scenario").unwrap().as_str(),
            Some("family ordered; dataset balanced; operation frost_count")
        );
        assert!(
            list[1]
                .get("tags")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t.as_str() == Some("native-control"))
        );
        assert_eq!(
            list[2].get("control").unwrap().as_str(),
            Some("unreviewed: no equivalent native control established")
        );
        let targets: BTreeSet<String> = ["benches/ordered_sets.rs".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            validate_sidecar(&sidecar, &targets, &TIMINGS, &STATUSES, &TAGS),
            Vec::<String>::new()
        );
        let missing: BTreeSet<String> = [
            "benches/ordered_sets.rs".to_string(),
            "benches/y.rs".to_string(),
        ]
        .into_iter()
        .collect();
        let errors = validate_sidecar(&sidecar, &missing, &TIMINGS, &STATUSES, &TAGS);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("benches/y.rs has no registered measured cases")),
            "{errors:?}"
        );
    }

    #[test]
    fn compare_rejects_new_operation_under_existing_prefix_and_stale_entries() {
        let sidecar = sidecar_for(listing(), "benches/x.rs");
        let executed = parse_listing(listing(), &TIMINGS).unwrap();
        assert_eq!(
            compare(&sidecar, "benches/x.rs", &executed),
            Vec::<String>::new()
        );
        // A new operation under the registered `ordered.balanced` prefix.
        let with_new = format!(
            "{}case\tordered.balanced.new_operation\toperation\n",
            listing()
        );
        let executed = parse_listing(&with_new, &TIMINGS).unwrap();
        let errors = compare(&sidecar, "benches/x.rs", &executed);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("ordered.balanced.new_operation is not registered"));
        // A registered case that no longer runs, and a timing change.
        let fewer = "case\tordered.balanced.frost_count\tdestructive-with-setup\n";
        let executed = parse_listing(fewer, &TIMINGS).unwrap();
        let errors = compare(&sidecar, "benches/x.rs", &executed);
        assert!(
            errors
                .iter()
                .any(|e| e
                    .contains("has timing destructive-with-setup but is registered as operation")),
            "{errors:?}"
        );
        assert_eq!(
            errors.iter().filter(|e| e.contains("stale entry")).count(),
            3,
            "{errors:?}"
        );
    }

    #[test]
    fn scaffold_adds_only_missing_entries() {
        let root =
            std::env::temp_dir().join(format!("frost-bench-inventory-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let executed = parse_listing(listing(), &TIMINGS).unwrap();
        assert_eq!(scaffold(&root, "benches/x.rs", &executed).unwrap(), 4);
        assert_eq!(scaffold(&root, "benches/x.rs", &executed).unwrap(), 0);
        let with_new = format!(
            "{}case\tordered.balanced.new_operation\toperation\n",
            listing()
        );
        let executed = parse_listing(&with_new, &TIMINGS).unwrap();
        assert_eq!(scaffold(&root, "benches/x.rs", &executed).unwrap(), 1);
        let sidecar = load_sidecar(&root).unwrap();
        assert_eq!(entries(&sidecar, "benches/x.rs").len(), 5);
        assert_eq!(
            compare(&sidecar, "benches/x.rs", &executed),
            Vec::<String>::new()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bench_tags_sidecar_validates_schema_and_exact_inventory_parity() {
        let sidecar = sidecar_for(listing(), "benches/ordered_sets.rs");
        let tags = build_tags_sidecar("frost-stored", &sidecar).unwrap();
        assert_eq!(
            validate_tags_sidecar(&tags, &sidecar, "frost-stored"),
            Vec::<String>::new()
        );
        let executed = parse_listing(listing(), &TIMINGS).unwrap();
        assert_eq!(
            compare_tags(&tags, "benches/ordered_sets.rs", &executed),
            Vec::<String>::new()
        );

        // Removing one entry from bench-tags.json fails parity validation.
        let mut incomplete = tags.clone();
        if let Json::Object(ref mut fields) = incomplete
            && let Some((_, Json::Object(targets))) =
                fields.iter_mut().find(|(k, _)| k == "targets")
            && let Some((_, Json::Array(list))) = targets.first_mut()
        {
            list.pop();
        }
        let errs = validate_tags_sidecar(&incomplete, &sidecar, "frost-stored");
        assert!(
            errs.iter().any(|e| e.contains("missing case")),
            "expected missing case parity error: {errs:?}"
        );
        let exec_errs = compare_tags(&incomplete, "benches/ordered_sets.rs", &executed);
        assert!(
            exec_errs
                .iter()
                .any(|e| e.contains("not registered in verification/metadata/bench-tags.json")),
            "expected missing executed tag error: {exec_errs:?}"
        );
    }

    #[test]
    fn bench_tags_rejects_non_array_target_sections_and_typed_value_drift() {
        let sidecar = sidecar_for(listing(), "benches/ordered_sets.rs");
        let tags = build_tags_sidecar("frost-stored", &sidecar).unwrap();

        // 1. Non-array target sections (null and object) MUST fail structural validation.
        for bad_val in [Json::Null, Json::Object(Vec::new())] {
            let mut malformed = tags.clone();
            if let Json::Object(ref mut fields) = malformed
                && let Some((_, Json::Object(targets))) =
                    fields.iter_mut().find(|(k, _)| k == "targets")
                && let Some((_, slot)) = targets.first_mut()
            {
                *slot = bad_val;
            }
            let errs = validate_tags_sidecar(&malformed, &sidecar, "frost-stored");
            assert!(
                errs.iter().any(|e| e.contains("must be an array")),
                "expected non-array target section error: {errs:?}"
            );
        }

        // 2. Valid-schema value drift (mutating role or size while keeping names intact) MUST fail compare_tags.
        let mut drifted = tags.clone();
        if let Json::Object(ref mut fields) = drifted
            && let Some((_, Json::Object(targets))) =
                fields.iter_mut().find(|(k, _)| k == "targets")
            && let Some((_, Json::Array(list))) = targets.first_mut()
            && let Some(Json::Object(entry)) = list.first_mut()
        {
            if let Some((_, val)) = entry.iter_mut().find(|(k, _)| k == "role") {
                *val = Json::Str("control".to_string());
            }
            if let Some((_, val)) = entry.iter_mut().find(|(k, _)| k == "size") {
                *val = Json::Int(64);
            }
        }
        let executed = parse_listing(listing(), &TIMINGS).unwrap();
        let drift_errs = compare_tags(&drifted, "benches/ordered_sets.rs", &executed);
        assert!(
            drift_errs.iter().any(|e| e.contains("field \"role\" drifted")),
            "expected role drift error: {drift_errs:?}"
        );
        assert!(
            drift_errs.iter().any(|e| e.contains("field \"size\" drifted")),
            "expected size drift error: {drift_errs:?}"
        );

        // 3. Runtime 4th-column metadata override mismatch MUST fail compare_tags even
        // when checked-in sidecar matches name-derived defaults.
        let runtime_override = "case\tordered.balanced.frost_count\toperation\t{\"family\":\"ordered\",\"crate\":\"frost-stored\",\"op\":\"count\",\"size\":null,\"role\":\"control\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"default\",\"frost\",\"ordered\"]}\n\
             case\tordered.balanced.std_count\toperation\n\
             case\tsnapshot.owned_load.1_readers.aggregate_ns_per_read\taggregate-readers\n\
             case\tsnapshot.raw_arc_swap_guard.1_readers.aggregate_ns_per_read\taggregate-readers\n";
        let executed_meta = parse_listing(runtime_override, &TIMINGS).unwrap();
        let meta_errs = compare_tags(&tags, "benches/ordered_sets.rs", &executed_meta);
        assert!(
            meta_errs.iter().any(|e| e.contains("field \"role\" drifted")),
            "expected runtime metadata override drift error: {meta_errs:?}"
        );

        // 3b. Strict runtime-tags mode rejects a missing 4th column in a mixed listing,
        // rejects non-string tag elements, and catches valid explicit overrides differing
        // from the checked-in sidecar.
        let strict_missing_errs = compare_tags_with_options(
            &tags,
            "benches/ordered_sets.rs",
            &executed_meta,
            true,
        );
        assert!(
            strict_missing_errs
                .iter()
                .any(|e| e.contains("ordered.balanced.std_count")
                    && e.contains("missing required runtime 4th metadata column")),
            "expected missing 4th column error under strict mode: {strict_missing_errs:?}"
        );

        let bad_tag_elem = "case\tordered.balanced.frost_count\toperation\t{\"family\":\"ordered\",\"crate\":\"frost-stored\",\"op\":\"count\",\"size\":null,\"role\":\"frost\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"default\",123,\"ordered\"]}\n\
             case\tordered.balanced.std_count\toperation\t{\"family\":\"ordered\",\"crate\":\"frost-stored\",\"op\":\"count\",\"size\":null,\"role\":\"control\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"control\",\"default\",\"ordered\"]}\n\
             case\tsnapshot.owned_load.1_readers.aggregate_ns_per_read\taggregate-readers\t{\"family\":\"snapshot\",\"crate\":\"frost-stored\",\"op\":\"load\",\"size\":1,\"role\":\"frost\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"default\",\"frost\",\"snapshot\"]}\n\
             case\tsnapshot.raw_arc_swap_guard.1_readers.aggregate_ns_per_read\taggregate-readers\t{\"family\":\"snapshot\",\"crate\":\"frost-stored\",\"op\":\"load\",\"size\":1,\"role\":\"control\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"control\",\"default\",\"snapshot\"]}\n";
        let executed_bad_tag = parse_listing(bad_tag_elem, &TIMINGS).unwrap();
        let bad_tag_errs = compare_tags_with_options(
            &tags,
            "benches/ordered_sets.rs",
            &executed_bad_tag,
            true,
        );
        assert!(
            bad_tag_errs
                .iter()
                .any(|e| e.contains("field \"tags\"[1] must be a non-empty string")),
            "expected non-string runtime tag error: {bad_tag_errs:?}"
        );

        let valid_override = "case\tordered.balanced.frost_count\toperation\t{\"family\":\"ordered\",\"crate\":\"frost-stored\",\"op\":\"custom_override_op\",\"size\":null,\"role\":\"frost\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"default\",\"frost\",\"ordered\"]}\n\
             case\tordered.balanced.std_count\toperation\t{\"family\":\"ordered\",\"crate\":\"frost-stored\",\"op\":\"count\",\"size\":null,\"role\":\"control\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"control\",\"default\",\"ordered\"]}\n\
             case\tsnapshot.owned_load.1_readers.aggregate_ns_per_read\taggregate-readers\t{\"family\":\"snapshot\",\"crate\":\"frost-stored\",\"op\":\"load\",\"size\":1,\"role\":\"frost\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"default\",\"frost\",\"snapshot\"]}\n\
             case\tsnapshot.raw_arc_swap_guard.1_readers.aggregate_ns_per_read\taggregate-readers\t{\"family\":\"snapshot\",\"crate\":\"frost-stored\",\"op\":\"load\",\"size\":1,\"role\":\"control\",\"hit_rate\":null,\"tier\":\"default\",\"tags\":[\"control\",\"default\",\"snapshot\"]}\n";
        let executed_override = parse_listing(valid_override, &TIMINGS).unwrap();
        let override_errs = compare_tags_with_options(
            &tags,
            "benches/ordered_sets.rs",
            &executed_override,
            true,
        );
        assert!(
            override_errs
                .iter()
                .any(|e| e.contains("field \"op\" drifted")),
            "expected explicit runtime override drift error: {override_errs:?}"
        );

        // 4. Paired extend_interleaved workload derives identical op for Frost and control.
        let frost_tag = derive_tag_entry(
            "frost-stored",
            "adaptive.sorted_threshold_8192.extend_interleaved_4096",
        );
        let ctrl_tag = derive_tag_entry("frost-stored", "btree.4096.extend_interleaved");
        assert_eq!(frost_tag.get("family"), ctrl_tag.get("family"));
        assert_eq!(frost_tag.get("op"), Some(&Json::Str("extend_interleaved".to_string())));
        assert_eq!(ctrl_tag.get("op"), Some(&Json::Str("extend_interleaved".to_string())));
        assert_eq!(frost_tag.get("size"), Some(&Json::Int(4096)));
        assert_eq!(ctrl_tag.get("size"), Some(&Json::Int(4096)));
        assert_eq!(frost_tag.get("role"), Some(&Json::Str("frost".to_string())));
        assert_eq!(ctrl_tag.get("role"), Some(&Json::Str("control".to_string())));

        // 5. Persistent imbl controls and *_control suffixes mirror runtime classifier.
        for ctrl_case in [
            "w2_backends.persistent_ord_map.n64.imbl_ord.lookup.hit_50",
            "w2_backends.persistent_hash_map.n64.imbl_hash.lookup.hit_50",
            "w2_backends.persistent_hash_map.n64.imbl_hash_rapid.lookup.hit_50",
            "w2_backends.custom_control.n64.lookup",
        ] {
            let entry = derive_tag_entry("frost-adapters", ctrl_case);
            assert_eq!(
                entry.get("role"),
                Some(&Json::Str("control".to_string())),
                "{ctrl_case} must classify as control"
            );
        }
        let rpds_entry = derive_tag_entry(
            "frost-adapters",
            "w2_backends.persistent_hash_map.n64.rpds_hash_rapid.lookup.hit_50",
        );
        assert_eq!(
            rpds_entry.get("role"),
            Some(&Json::Str("frost".to_string()))
        );
    }
}
