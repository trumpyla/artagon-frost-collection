//! Small, dependency-free timing support shared by the benchmark targets.
//!
//! Samples are warm-cache wall-clock measurements, not statistical confidence
//! intervals. Raw samples remain in execution order so drift is visible.

#![allow(
    clippy::pedantic,
    reason = "test-support code moved unchanged from tests/ and benches/"
)]

/// The workload factories, re-exported so a benchmark target can reach them
/// through the same module as the timing helpers.
pub use crate::bench_workloads;
pub use crate::workload;

use crate::bench_workloads::BenchFilter;
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Number of timed samples per case; the reported median is the middle one.
pub const SAMPLE_COUNT: usize = 7;
const MIN_BATCH: Duration = Duration::from_millis(4);
const QUICK_MIN_BATCH: Duration = Duration::from_millis(1);
const MAX_OP_ITERATIONS: u32 = 1 << 24;
const QUICK_MAX_OP_ITERATIONS: u32 = 2_048;
const MAX_SETUP_ITERATIONS: u32 = 256;
const QUICK_MAX_SETUP_ITERATIONS: u32 = 16;

/// Allowed keys in `FROST_BENCH_TAGS` queries.
pub const KNOWN_TAG_KEYS: [&str; 8] = [
    "family", "crate", "op", "size", "role", "hit_rate", "tier", "tag",
];

static EXECUTED_CASES: AtomicUsize = AtomicUsize::new(0);
static BENCH_CRATE_OVERRIDE: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static CASE_TAG_REGISTRY: OnceLock<Mutex<BTreeMap<String, BenchCaseMeta>>> = OnceLock::new();

/// Typed metadata attached to a benchmark case for structured `FROST_BENCH_TAGS`
/// filtering and companion `bench-tags.json` generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchCaseMeta {
    /// Logical collection or index family (for example `"ordered_map"`, `"mphf"`).
    pub family: String,
    /// Owning workspace package name (for example `"frost-stored"`).
    pub crate_name: String,
    /// Normalized operation name (for example `"lookup"`, `"build"`, `"stab"`).
    pub op: String,
    /// Logical element cardinality when defined by the case.
    pub size: Option<usize>,
    /// `"frost"` for Frost candidates or `"control"` for native controls.
    pub role: String,
    /// Query hit percentage (`0..=100`) when applicable.
    pub hit_rate: Option<usize>,
    /// Execution tier (`"default"`, `"scaling"`, `"cold"`, or `"guardrail"`).
    pub tier: String,
    /// Sorted, deduplicated ASCII tags.
    pub tags: Vec<String>,
}

/// One parsed AND-ed clause inside a `FROST_BENCH_TAGS` query expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagClause {
    /// Allowed metadata key (`family`, `crate`, `op`, `size`, `role`, `hit_rate`, `tier`, `tag`).
    pub key: String,
    /// Whether this clause is negated via `no:`.
    pub negated: bool,
    /// Non-empty OR-ed list of accepted values for `key`.
    pub values: Vec<String>,
}

/// Parsed `FROST_BENCH_TAGS` structured filter expression.
///
/// Grammar (strictly within `FILTER_RE` ASCII `[A-Za-z0-9_.:;=+-]`):
/// - `;` separates AND-ed clauses (repeated `tag=` clauses are AND-ed)
/// - `+` separates OR-ed values within one key
/// - `no:` negates a clause (`role=no:control` or `no:role=control`)
/// - Only [`KNOWN_TAG_KEYS`] are accepted; invalid syntax or unknown keys return `Err`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BenchTagFilter {
    raw: Option<String>,
    clauses: Vec<TagClause>,
}

fn is_valid_filter_expr(expr: &str) -> bool {
    let bytes = expr.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if !(bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_') {
        return false;
    }
    bytes.iter().all(|&b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b';' | b'=' | b'+' | b'-')
    })
}

fn is_valid_value_token(tok: &str) -> bool {
    !tok.is_empty()
        && !tok.starts_with("no:")
        && tok
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

fn normalize_query_value(key: &str, raw: &str) -> Result<String, String> {
    if !is_valid_value_token(raw) {
        return Err(format!("invalid value token {raw:?} for key {key:?}"));
    }
    match key {
        "size" => {
            if raw == "none" {
                return Ok("none".to_string());
            }
            let digits = raw.strip_prefix('n').unwrap_or(raw);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!(
                    "size value {raw:?} must be a non-negative integer, n<N>, or \"none\""
                ));
            }
            let parsed = digits
                .parse::<usize>()
                .map_err(|_| format!("size value {raw:?} overflows usize"))?;
            Ok(parsed.to_string())
        }
        "hit_rate" => {
            if raw == "none" {
                return Ok("none".to_string());
            }
            let digits = raw.strip_prefix("hit_").unwrap_or(raw);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!(
                    "hit_rate value {raw:?} must be 0..=100, hit_<N>, or \"none\""
                ));
            }
            let parsed = digits
                .parse::<usize>()
                .map_err(|_| format!("hit_rate value {raw:?} overflows usize"))?;
            if parsed > 100 {
                return Err(format!("hit_rate value {raw:?} exceeds 100"));
            }
            Ok(parsed.to_string())
        }
        _ => Ok(raw.to_string()),
    }
}

impl BenchTagFilter {
    /// Parse a `FROST_BENCH_TAGS` expression string.
    ///
    /// An empty string returns an inactive (match-all) filter.
    pub fn parse(expr: &str) -> Result<Self, String> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        if !is_valid_filter_expr(trimmed) {
            return Err(format!(
                "expression contains characters outside [A-Za-z0-9_.:;=+-] or invalid leading character: {trimmed:?}"
            ));
        }
        let mut clauses = Vec::new();
        for raw_clause in trimmed.split(';') {
            if raw_clause.is_empty() {
                return Err("empty ';' clause in FROST_BENCH_TAGS".to_string());
            }
            let (prefix_neg, body) = match raw_clause.strip_prefix("no:") {
                Some(rest) => (true, rest),
                None => (false, raw_clause),
            };
            let Some((key, raw_rhs)) = body.split_once('=') else {
                return Err(format!(
                    "clause {raw_clause:?} is missing '=' key=value separator"
                ));
            };
            if raw_rhs.contains('=') {
                return Err(format!(
                    "clause {raw_clause:?} contains multiple '=' separators"
                ));
            }
            if !KNOWN_TAG_KEYS.contains(&key) {
                return Err(format!(
                    "unknown tag key {key:?} (allowed keys: {})",
                    KNOWN_TAG_KEYS.join(", ")
                ));
            }
            let (rhs_neg, rhs) = match raw_rhs.strip_prefix("no:") {
                Some(rest) => {
                    if prefix_neg {
                        return Err(format!("double negation in clause {raw_clause:?}"));
                    }
                    (true, rest)
                }
                None => (false, raw_rhs),
            };
            if rhs.is_empty() {
                return Err(format!("missing value after '=' in clause {raw_clause:?}"));
            }
            let mut values = Vec::new();
            for part in rhs.split('+') {
                if part.is_empty() {
                    return Err(format!("empty '+' alternative in clause {raw_clause:?}"));
                }
                values.push(normalize_query_value(key, part)?);
            }
            clauses.push(TagClause {
                key: key.to_string(),
                negated: prefix_neg || rhs_neg,
                values,
            });
        }
        Ok(Self {
            raw: Some(trimmed.to_string()),
            clauses,
        })
    }

    /// Read and parse `FROST_BENCH_TAGS` from the process environment.
    ///
    /// Inventory mode (`FROST_BENCH_LIST=1`) returns an inactive filter so
    /// listing always emits every registered case.
    pub fn try_from_env() -> Result<Self, String> {
        if listing() {
            return Ok(Self::default());
        }
        let Ok(raw) = std::env::var("FROST_BENCH_TAGS") else {
            return Ok(Self::default());
        };
        if raw.trim().is_empty() {
            return Ok(Self::default());
        }
        Self::parse(&raw)
    }

    /// Read `FROST_BENCH_TAGS` from the environment, exiting with status `2`
    /// on invalid syntax or unknown key.
    pub fn from_env_or_exit() -> Self {
        match Self::try_from_env() {
            Ok(filter) => filter,
            Err(message) => {
                let raw = std::env::var("FROST_BENCH_TAGS").unwrap_or_default();
                eprintln!("error: invalid FROST_BENCH_TAGS={raw:?}: {message}");
                std::process::exit(2);
            }
        }
    }

    /// Return `true` when at least one tag clause is active.
    #[inline]
    pub fn is_active(&self) -> bool {
        !self.clauses.is_empty()
    }

    /// Borrow the raw expression string when active.
    #[inline]
    pub fn raw(&self) -> Option<&str> {
        self.raw.as_deref()
    }

    /// Return `true` when this filter explicitly opts into scaling-tier cases.
    pub fn explicitly_selects_scaling(&self) -> bool {
        const SCALING_ONLY_SIZES: [&str; 6] = ["256", "1000", "4095", "4097", "10000", "50000"];
        self.clauses.iter().any(|clause| {
            if clause.negated {
                return false;
            }
            match clause.key.as_str() {
                "tier" => clause.values.iter().any(|v| v == "scaling"),
                "tag" => clause
                    .values
                    .iter()
                    .any(|v| matches!(v.as_str(), "scaling" | "non_pow2" | "string_key")),
                "size" => clause
                    .values
                    .iter()
                    .any(|v| SCALING_ONLY_SIZES.contains(&v.as_str())),
                "family" => clause.values.iter().any(|v| v.ends_with("_str")),
                _ => false,
            }
        })
    }

    /// Return `true` when this filter explicitly opts into cold-cache cases.
    pub fn explicitly_selects_cold(&self) -> bool {
        self.clauses.iter().any(|clause| {
            if clause.negated {
                return false;
            }
            match clause.key.as_str() {
                "tier" | "tag" => clause.values.iter().any(|v| v == "cold"),
                "op" => clause.values.iter().any(|v| v == "cold_get"),
                _ => false,
            }
        })
    }

    /// Evaluate all AND-ed clauses against `meta`.
    pub fn matches(&self, meta: &BenchCaseMeta) -> bool {
        let size_str = meta
            .size
            .map_or_else(|| "none".to_string(), |n| n.to_string());
        let hit_str = meta
            .hit_rate
            .map_or_else(|| "none".to_string(), |h| h.to_string());
        for clause in &self.clauses {
            let hit = match clause.key.as_str() {
                "family" => clause.values.iter().any(|v| v == &meta.family),
                "crate" => clause.values.iter().any(|v| v == &meta.crate_name),
                "op" => clause.values.iter().any(|v| v == &meta.op),
                "size" => clause.values.iter().any(|v| v == &size_str),
                "role" => clause.values.iter().any(|v| v == &meta.role),
                "hit_rate" => clause.values.iter().any(|v| v == &hit_str),
                "tier" => clause.values.iter().any(|v| v == &meta.tier),
                "tag" => clause
                    .values
                    .iter()
                    .any(|v| meta.tags.iter().any(|t| t == v)),
                _ => false,
            };
            if clause.negated {
                if hit {
                    return false;
                }
            } else if !hit {
                return false;
            }
        }
        true
    }
}

/// Set an explicit package name hint used when deriving case metadata.
pub fn set_bench_crate(crate_name: &str) {
    let lock = BENCH_CRATE_OVERRIDE.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(crate_name.to_string());
    }
}

/// Register explicit typed metadata for a benchmark case name.
pub fn register_case_meta(name: &str, meta: BenchCaseMeta) {
    let lock = CASE_TAG_REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()));
    if let Ok(mut guard) = lock.lock() {
        guard.insert(name.to_string(), meta);
    }
}

fn active_crate_hint() -> Option<String> {
    if let Some(lock) = BENCH_CRATE_OVERRIDE.get()
        && let Ok(guard) = lock.lock()
        && let Some(ref name) = *guard
    {
        return Some(name.clone());
    }
    std::env::var("FROST_BENCH_PKG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("CARGO_PKG_NAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
}

fn infer_crate_from_name(name: &str) -> &'static str {
    let segs: Vec<&str> = name.split('.').collect();
    let first = segs.first().copied().unwrap_or("");
    let second = segs.get(1).copied().unwrap_or("");
    match first {
        "normal" | "adaptive" => "frost-stored",
        "scaling" => {
            if second.starts_with("mphf") || second.starts_with("static_func") {
                "frost-mphf"
            } else if second.starts_with("filter")
                || second.starts_with("fuse")
                || second.starts_with("xor")
                || second.starts_with("blocked_bloom")
            {
                "frost-filter"
            } else if second.starts_with("interval") || second.starts_with("lpm") {
                "frost-interval"
            } else if second.starts_with("ef")
                || second.starts_with("rank_select")
                || second.starts_with("int_")
            {
                "frost-integer"
            } else if second.starts_with("prefix") {
                "frost-trie"
            } else {
                "frost-stored"
            }
        }
        "mphf" => "frost-mphf",
        "filter" => "frost-filter",
        "prefix" => "frost-trie",
        "interval_idx" | "interval" | "lpm" => "frost-interval",
        "snapshot" => "frost-concurrent",
        "ef" | "ef_map" | "rank_select" | "sorted_vec" | "sorted_positions" | "btree_map"
        | "int_bag" | "int_bimap" | "int_map" | "int_mm" | "integer" | "u32" | "u64" | "i64"
        | "user_id" | "million_even" | "small_run32" => "frost-integer",
        "btree" => {
            if second.starts_with("gap")
                || second.starts_with("seam")
                || second.starts_with("clustered")
            {
                "frost-integer"
            } else {
                "frost-stored"
            }
        }
        "ordered" | "hash" | "roaring" | "dense" => "frost-collections",
        _ => "workspace",
    }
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
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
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

/// Deterministically derive typed benchmark case metadata from `case_name`
/// and an optional owning crate name.
pub fn derive_case_meta(crate_hint: Option<&str>, name: &str) -> BenchCaseMeta {
    let segs: Vec<&str> = name.split('.').collect();
    let first = segs.first().copied().unwrap_or("");
    let second = segs.get(1).copied().unwrap_or("");
    let crate_name = crate_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| infer_crate_from_name(name).to_string(), str::to_string);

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
            } else if crate_name == "frost-stored"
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
        "control".to_string()
    } else {
        "frost".to_string()
    };

    let tier = if first == "scaling" {
        "scaling".to_string()
    } else if op == "cold_get" {
        "cold".to_string()
    } else if op == "contained_in" || op == "containing" {
        "guardrail".to_string()
    } else {
        "default".to_string()
    };

    let mut tag_set = BTreeSet::new();
    tag_set.insert(tier.clone());
    tag_set.insert(role.clone());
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
    if matches!(
        crate_name.as_str(),
        "frost-mphf" | "frost-filter" | "frost-trie"
    ) || matches!(family.as_str(), "ef" | "ef_map" | "rank_select" | "lpm")
    {
        tag_set.insert("exotic".to_string());
    }
    if family.contains("ordered") || family.contains("bimap") {
        tag_set.insert("ordered".to_string());
    }
    if family.contains("hash") {
        tag_set.insert("hash".to_string());
    }
    if crate_name == "frost-interval" {
        tag_set.insert("interval".to_string());
    }
    if crate_name == "frost-integer" {
        tag_set.insert("integer".to_string());
    }

    BenchCaseMeta {
        family,
        crate_name,
        op,
        size,
        role,
        hit_rate,
        tier,
        tags: tag_set.into_iter().collect(),
    }
}

/// Look up explicitly registered metadata for `name`, falling back to
/// deterministic derivation via [`derive_case_meta`].
pub fn case_meta(name: &str) -> BenchCaseMeta {
    if let Some(lock) = CASE_TAG_REGISTRY.get()
        && let Ok(guard) = lock.lock()
        && let Some(meta) = guard.get(name)
    {
        return meta.clone();
    }
    let hint = active_crate_hint();
    derive_case_meta(hint.as_deref(), name)
}

/// Opt-in scaling tier activation: active during `FROST_BENCH_LIST=1`, disabled
/// during `FROST_BENCH_QUICK=1`, and otherwise enabled when
/// `FROST_BENCH_SCALING=1` or when `FROST_BENCH_FILTER`/`FROST_BENCH_TAGS`
/// explicitly targets scaling cases.
pub fn scaling_mode() -> bool {
    if listing() {
        return true;
    }
    if quick_mode() {
        return false;
    }
    if std::env::var_os("FROST_BENCH_SCALING").is_some_and(|v| v == "1") {
        return true;
    }
    if BenchFilter::from_env()
        .needle()
        .is_some_and(|sub| sub.contains("scaling"))
    {
        return true;
    }
    BenchTagFilter::from_env_or_exit().explicitly_selects_scaling()
}

/// Return `true` when `FROST_BENCH_TAGS` explicitly selects cold-cache cases.
pub fn tags_select_cold() -> bool {
    BenchTagFilter::from_env_or_exit().explicitly_selects_cold()
}

pub(crate) fn matches_tags_and_tier(name: &str) -> bool {
    let tag_filter = BenchTagFilter::from_env_or_exit();
    let meta = case_meta(name);
    if meta.tier == "scaling" && !scaling_mode() {
        return false;
    }
    tag_filter.matches(&meta)
}

/// Print the CSV header row for the timing output.
///
/// In quick smoke mode (`FROST_BENCH_QUICK=1`), emits an in-band comment marker
/// on the first line so quick output can never be mistaken for publishable full
/// benchmark data.
pub fn header() {
    if !listing() {
        let _ = BenchTagFilter::from_env_or_exit();
    }
    if quick_mode() {
        println!("# frost-bench mode=quick publishable=false");
    }
    println!(
        "case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns"
    );
}

/// Convert a benchmark cardinality to `u64`.
pub fn as_u64(value: usize) -> u64 {
    u64::try_from(value).expect("benchmark cardinality fits u64")
}

/// Print one CSV row: the case name, iterations, median, min and max, then every raw sample in nanoseconds.
pub fn report(name: &str, iterations: u32, samples: [f64; SAMPLE_COUNT]) {
    EXECUTED_CASES.fetch_add(1, Ordering::Relaxed);
    let mut sorted = samples;
    sorted.sort_by(f64::total_cmp);
    print!(
        "{name},{iterations},{:.3},{:.3},{:.3}",
        sorted[SAMPLE_COUNT / 2],
        sorted[0],
        sorted[SAMPLE_COUNT - 1]
    );
    for sample in samples {
        print!(",{sample:.3}");
    }
    println!();
}

fn elapsed(iterations: u32, kernel: &mut impl FnMut() -> u64) -> Duration {
    let started = Instant::now();
    for _ in 0..iterations {
        black_box(kernel());
    }
    started.elapsed()
}

/// Inventory mode: when `FROST_BENCH_LIST` equals `"1"` exactly, every
/// registered case prints one `case<TAB>name<TAB>timing` line to stdout and
/// timing is skipped, so a validator can compare the executed inventory with
/// the catalog. Empty or `"0"` values do not activate listing mode.
pub fn listing() -> bool {
    std::env::var_os("FROST_BENCH_LIST").is_some_and(|value| value == "1")
}

/// Quick smoke mode: when `FROST_BENCH_QUICK` equals `"1"` exactly and
/// inventory listing is inactive, benchmarks restrict fixtures to their
/// documented quick roster and cap per-sample calibration budgets.
///
/// Listing mode (`FROST_BENCH_LIST=1`) always takes precedence over quick mode.
pub fn quick_mode() -> bool {
    !listing() && std::env::var_os("FROST_BENCH_QUICK").is_some_and(|value| value == "1")
}

/// Read the active benchmark case filter (`FROST_BENCH_FILTER`).
///
/// Always inactive during `FROST_BENCH_LIST=1`.
pub fn active_filter() -> BenchFilter {
    BenchFilter::from_env()
}

/// Return `true` if `name` should run under the active environment settings.
///
/// Always returns `true` in listing mode (`FROST_BENCH_LIST=1`).
pub fn matches_filter(name: &str) -> bool {
    listing() || BenchFilter::from_env().matches(name)
}

/// Number of benchmark cases listed or timed so far in this process.
pub fn executed_cases() -> usize {
    EXECUTED_CASES.load(Ordering::Relaxed)
}

/// Reset the process-wide executed case counter (intended for harness checks).
pub fn reset_executed_cases() {
    EXECUTED_CASES.store(0, Ordering::Relaxed);
}

/// Finalize a benchmark binary run and exit with status `2` when an explicit
/// `FROST_BENCH_FILTER` or `FROST_BENCH_TAGS` matched zero cases (or when
/// `FROST_BENCH_TAGS` has invalid syntax or an unknown key).
pub fn finish() {
    if listing() {
        return;
    }
    let filter = BenchFilter::from_env();
    let tag_filter = BenchTagFilter::from_env_or_exit();
    if (filter.is_active() || tag_filter.is_active()) && executed_cases() == 0 {
        match (filter.needle(), tag_filter.raw()) {
            (Some(needle), Some(tags)) => eprintln!(
                "error: FROST_BENCH_FILTER={needle:?} and FROST_BENCH_TAGS={tags:?} matched zero benchmark cases"
            ),
            (Some(needle), None) => {
                eprintln!("error: FROST_BENCH_FILTER={needle:?} matched zero benchmark cases");
            }
            (None, Some(tags)) => {
                eprintln!("error: FROST_BENCH_TAGS={tags:?} matched zero benchmark cases");
            }
            (None, None) => unreachable!(),
        }
        std::process::exit(2);
    }
}

/// Register explicit typed metadata and measure a reusable operation.
pub fn measure_tagged(name: &str, meta: BenchCaseMeta, expected: u64, kernel: impl FnMut() -> u64) {
    register_case_meta(name, meta);
    measure(name, expected, kernel);
}

/// Register explicit typed metadata and measure a destructive operation with setup.
pub fn measure_with_setup_tagged<T>(
    name: &str,
    meta: BenchCaseMeta,
    expected: u64,
    setup: impl FnMut() -> T,
    kernel: impl FnMut(&mut T) -> u64,
) {
    register_case_meta(name, meta);
    measure_with_setup(name, expected, setup, kernel);
}

/// Register explicit typed metadata and measure a constructing/consuming operation.
pub fn measure_with_setup_output_tagged<T, O>(
    name: &str,
    meta: BenchCaseMeta,
    expected: u64,
    setup: impl FnMut() -> T,
    kernel: impl FnMut(T) -> O,
    verify: impl FnMut(&O) -> u64,
) {
    register_case_meta(name, meta);
    measure_with_setup_output(name, expected, setup, kernel, verify);
}

/// Opt-in metadata emission during `FROST_BENCH_LIST=1` so the catalog
/// validator can compare effective runtime typed metadata against checked-in
/// `bench-tags.json` while keeping the default 3-column listing unchanged.
pub fn listing_meta() -> bool {
    listing() && std::env::var_os("FROST_BENCH_LIST_META").is_some_and(|value| value == "1")
}

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Serialize `meta` to a compact single-line JSON object without external crates.
pub fn format_case_meta_json(meta: &BenchCaseMeta) -> String {
    let size = meta
        .size
        .map_or_else(|| "null".to_string(), |n| n.to_string());
    let hit_rate = meta
        .hit_rate
        .map_or_else(|| "null".to_string(), |h| h.to_string());
    let mut tags = String::from("[");
    for (idx, tag) in meta.tags.iter().enumerate() {
        if idx > 0 {
            tags.push(',');
        }
        tags.push('"');
        tags.push_str(&json_escape_str(tag));
        tags.push('"');
    }
    tags.push(']');
    format!(
        "{{\"family\":\"{}\",\"crate\":\"{}\",\"op\":\"{}\",\"size\":{},\"role\":\"{}\",\"hit_rate\":{},\"tier\":\"{}\",\"tags\":{}}}",
        json_escape_str(&meta.family),
        json_escape_str(&meta.crate_name),
        json_escape_str(&meta.op),
        size,
        json_escape_str(&meta.role),
        hit_rate,
        json_escape_str(&meta.tier),
        tags,
    )
}

/// Print the inventory line for `name` when listing; returns whether timing
/// must be skipped (either because listing mode is active or because
/// `FROST_BENCH_FILTER` does not match `name`).
///
/// Benchmarks that call `report` directly must consult this before their own
/// timing loops.
pub fn list_case(name: &str, timing: &str) -> bool {
    if listing() {
        if listing_meta() {
            let meta = case_meta(name);
            println!("case\t{name}\t{timing}\t{}", format_case_meta_json(&meta));
        } else {
            println!("case\t{name}\t{timing}");
        }
        EXECUTED_CASES.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    !BenchFilter::from_env().matches(name)
}

/// Measure a reusable operation with inputs prepared by the caller.
pub fn measure(name: &str, expected: u64, mut kernel: impl FnMut() -> u64) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    assert_eq!(black_box(kernel()), expected, "benchmark answer: {name}");
    if list_case(name, "operation") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_OP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_OP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed(iterations, &mut kernel) < min_batch && iterations < max_iterations {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed(iterations, &mut kernel).as_secs_f64() * 1e9 / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_with_setup<T>(
    iterations: u32,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(&mut T) -> u64,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    for _ in 0..iterations {
        let mut input = setup();
        let started = Instant::now();
        let output = black_box(kernel(black_box(&mut input)));
        elapsed += started.elapsed();
        black_box(output);
        // Input construction and the remaining fixture's destruction are
        // outside timing. Destruction performed by the operation is included.
        drop(input);
    }
    elapsed
}

/// Measure a destructive operation on a freshly prepared input each time.
///
/// This times each invocation separately to keep setup outside the region;
/// use it for operations lasting microseconds or longer, where timer overhead
/// is small. Allocations and drops performed inside `kernel` are included.
pub fn measure_with_setup<T>(
    name: &str,
    expected: u64,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(&mut T) -> u64,
) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let mut preflight = setup();
    assert_eq!(
        black_box(kernel(black_box(&mut preflight))),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_SETUP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_SETUP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed_with_setup(iterations, &mut setup, &mut kernel) < min_batch
        && iterations < max_iterations
    {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_with_setup(iterations, &mut setup, &mut kernel).as_secs_f64() * 1e9
            / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_with_setup_output<T, O>(
    iterations: u32,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(T) -> O,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    let mut result_slot: Option<O> = None;
    for _ in 0..iterations {
        let input = setup();
        let started = Instant::now();
        let output = black_box(kernel(black_box(input)));
        elapsed += started.elapsed();
        // Retain the produced output in a slot and drop it outside timing.
        let previous = result_slot.replace(output);
        drop(previous);
        drop(result_slot.take());
    }
    elapsed
}

/// Measure a consuming or constructing operation on a freshly prepared input
/// each time, retaining the produced output `O` in an owned slot dropped
/// outside the timed region.
///
/// Input preparation (`setup`), exact output verification (`verify`), and final
/// destruction of the produced output stay outside timing. Allocations and
/// internal drops executed by `kernel` itself remain included.
pub fn measure_with_setup_output<T, O>(
    name: &str,
    expected: u64,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(T) -> O,
    mut verify: impl FnMut(&O) -> u64,
) {
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let preflight_output = black_box(kernel(black_box(setup())));
    assert_eq!(
        verify(&preflight_output),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight_output);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let (min_batch, max_iterations) = if quick_mode() {
        (QUICK_MIN_BATCH, QUICK_MAX_SETUP_ITERATIONS)
    } else {
        (MIN_BATCH, MAX_SETUP_ITERATIONS)
    };
    let mut iterations = 1_u32;
    while elapsed_with_setup_output(iterations, &mut setup, &mut kernel) < min_batch
        && iterations < max_iterations
    {
        iterations *= 2;
    }
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_with_setup_output(iterations, &mut setup, &mut kernel).as_secs_f64()
            * 1e9
            / f64::from(iterations);
    }
    report(name, iterations, samples);
}

fn elapsed_batched_setup_output<T, O>(
    outer_iters: u32,
    batch_k: usize,
    setup: &mut impl FnMut() -> T,
    kernel: &mut impl FnMut(T) -> O,
) -> Duration {
    let mut elapsed = Duration::ZERO;
    for _ in 0..outer_iters {
        let mut inputs = Vec::with_capacity(batch_k);
        for _ in 0..batch_k {
            inputs.push(setup());
        }
        let mut outputs = Vec::with_capacity(batch_k);
        let started = Instant::now();
        for item in inputs {
            outputs.push(black_box(kernel(black_box(item))));
        }
        elapsed += started.elapsed();
        black_box(&outputs);
        // Destruction of all `batch_k` outputs stays outside timing.
        drop(outputs);
    }
    elapsed
}

/// Measure a fast O(1) consuming operation by preparing `batch_k` inputs
/// outside timing, timing one loop over all `batch_k` consuming calls into a
/// pre-allocated output vector, and dropping all `batch_k` outputs after the
/// clock stops.
///
/// This prevents single-call timer-tick quantization (for example ~41.7 ns
/// ticks on Apple Silicon) from dominating sub-100 ns consuming moves.
pub fn measure_batched_setup_output<T, O>(
    name: &str,
    expected: u64,
    batch_k: usize,
    mut setup: impl FnMut() -> T,
    mut kernel: impl FnMut(T) -> O,
    mut verify: impl FnMut(&O) -> u64,
) {
    assert!(
        batch_k > 0,
        "measure_batched_setup_output requires batch_k > 0"
    );
    if !listing() && !BenchFilter::from_env().matches(name) {
        return;
    }
    let preflight_output = black_box(kernel(black_box(setup())));
    assert_eq!(
        verify(&preflight_output),
        expected,
        "benchmark answer: {name}"
    );
    drop(preflight_output);
    if list_case(name, "destructive-with-setup") {
        return;
    }
    let effective_k = if quick_mode() {
        batch_k.min(8)
    } else {
        batch_k
    };
    let (min_batch, max_outer) = if quick_mode() {
        (QUICK_MIN_BATCH, 4_u32)
    } else {
        (MIN_BATCH, 32_u32)
    };
    let mut outer = 1_u32;
    while elapsed_batched_setup_output(outer, effective_k, &mut setup, &mut kernel) < min_batch
        && outer < max_outer
    {
        outer *= 2;
    }
    let total_calls = outer.saturating_mul(u32::try_from(effective_k).unwrap_or(u32::MAX));
    let mut samples = [0.0; SAMPLE_COUNT];
    for sample in &mut samples {
        *sample = elapsed_batched_setup_output(outer, effective_k, &mut setup, &mut kernel)
            .as_secs_f64()
            * 1e9
            / f64::from(total_calls);
    }
    report(name, total_calls, samples);
}
