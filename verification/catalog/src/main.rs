//! Discovery and validation of the Frost test/benchmark metadata catalog.
//!
//! A catalog is a JSON sidecar at `<base>/verification/metadata/catalog.json`.
//! The repository root has one, for repository tooling and isolated packages;
//! each package of the root manifest may have its own, with paths relative to
//! the package. The files share one namespace of contract and case IDs. This
//! tool discovers every `#[test]` function and benchmark target of the root
//! manifest's packages and of the isolated manifests the catalogs list, then
//! checks that the catalogs are complete and internally consistent. It
//! reports catalog counts separately from API obligation coverage, which this
//! tool does not measure: a cataloged case is a traceability link, not
//! evidence that an obligation is exercised.
//!
//! ```text
//! cargo run --locked --manifest-path verification/catalog/Cargo.toml -- check --root .
//! cargo run --locked --manifest-path verification/catalog/Cargo.toml -- scaffold --root .
//! ```

mod bench;
mod discovery;
mod json;

use json::Json;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use syn::{Attribute, Expr, ImplItem, Item, Meta, Stmt, TraitItem};

const SCHEMA: &str = "frost-verification-catalog/1";
const CATALOG_PATH: &str = "verification/metadata/catalog.json";
const CASE_FIELDS: [&str; 16] = [
    "id",
    "file",
    "selector",
    "status",
    "kind",
    "tags",
    "features",
    "area",
    "provenance",
    "contracts",
    "oracle",
    "scenario",
    "seed",
    "target",
    "cfg",
    "cost",
];
const CASE_OPTIONAL_FIELDS: [&str; 2] = ["timing", "control"];
/// `curated`: semantics reviewed by a person. `unreviewed`: structural
/// metadata only; no semantic coverage claim.
const STATUSES: [&str; 2] = ["curated", "unreviewed"];
const TAGS: [&str; 42] = [
    "ordered",
    "hash",
    "vec",
    "adaptive",
    "inline",
    "buf",
    "domain",
    "integer",
    "interval",
    "profile",
    "bitmap",
    "roaring",
    "concurrent",
    "snapshot",
    "adapters",
    "backends",
    // Phase E5 exotic profiles and features, first used by `T51` (ADR-0020).
    "prefix",
    "mphf",
    "succinct",
    "lpm",
    // Phase E6 filters and static functions, first used by `T61` (ADR-0020).
    "filter",
    "static-func",
    "freeze-thaw",
    "set-algebra",
    "list-algebra",
    "map-algebra",
    "bag-algebra",
    "multimap-algebra",
    "bimap-algebra",
    "allen",
    "map-entry",
    "iterator",
    "ownership",
    "zero-alloc",
    "footprint",
    "factory",
    "catalog",
    "native-control",
    "integration",
    "benchmark",
    "root-contract",
    "unreviewed",
];
const AREAS: [&str; 14] = [
    "family",
    "adaptive",
    "buf",
    "domain",
    "integer",
    "interval",
    "backends",
    "adapters",
    "concurrent",
    // Phase E5 packages `frost-trie` and `frost-mphf` (ADR-0020).
    "trie",
    "mphf",
    "filter",
    "verification",
    "support",
];
const TIMINGS: [&str; 3] = ["operation", "destructive-with-setup", "aggregate-readers"];
const KINDS: [&str; 10] = [
    "differential",
    "exhaustive",
    "property",
    "regression",
    "model",
    "ownership",
    "contract",
    "benchmark",
    "example",
    "unreviewed",
];
const SEEDS: [&str; 5] = ["none", "fixed", "proptest", "factory", "unreviewed"];
const COSTS: [&str; 5] = ["fast", "bounded", "slow", "timed", "unreviewed"];

/// One discovered test function or benchmark target.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Discovered {
    /// Top-level Cargo target file, for example `tests/families.rs`.
    target: String,
    /// Source file that holds the selector (a module file for `#[path]` modules).
    file: String,
    selector: String,
    kind: String,
    features: Vec<String>,
    available_features: Vec<String>,
    cfg: String,
}

#[derive(Default)]
struct Report {
    errors: Vec<String>,
    discovered_tests: usize,
    discovered_benches: usize,
    cases: usize,
    curated: usize,
    scaffolded: usize,
    unreviewed_cases: Vec<(String, String)>,
    /// Measured benchmark cases registered in the inventory sidecar.
    measured_cases: usize,
    contracts: usize,
    contracts_without_curated_cases: Vec<String>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_cli(&args, &mut std::io::stdout(), &mut std::io::stderr())
}

struct CliArgs {
    command: String,
    root: PathBuf,
    require_curated: bool,
    require_obligations: bool,
    require_runtime_tags: bool,
    extra: Vec<String>,
}

fn run_cli(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    let CliArgs {
        command,
        root,
        require_curated,
        require_obligations,
        require_runtime_tags,
        extra,
    } = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            let _ = writeln!(stderr, "{message}");
            return ExitCode::from(2);
        }
    };
    if require_curated && command != "check" {
        let _ = writeln!(stderr, "--require-curated is only valid with `check`");
        return ExitCode::from(2);
    }
    if require_obligations && command != "check" {
        let _ = writeln!(stderr, "--require-obligations is only valid with `check`");
        return ExitCode::from(2);
    }
    if require_runtime_tags && command != "inventory" {
        let _ = writeln!(stderr, "--require-runtime-tags is only valid with `inventory`");
        return ExitCode::from(2);
    }
    match command.as_str() {
        "inventory" => {
            let [target, file] = extra.as_slice() else {
                let _ = writeln!(
                    stderr,
                    "usage: frost-catalog inventory <bench target path> <FROST_BENCH_LIST output file> [--root DIR] [--require-runtime-tags]"
                );
                return ExitCode::from(2);
            };
            match inventory_with_options(&root, target, Path::new(file), require_runtime_tags) {
                Ok(errors) if errors.is_empty() => {
                    let _ = writeln!(
                        stdout,
                        "inventory {target}: executed cases match {} exactly",
                        bench::SIDECAR_PATH
                    );
                    ExitCode::SUCCESS
                }
                Ok(errors) => {
                    for error in &errors {
                        let _ = writeln!(stdout, "error: {error}");
                    }
                    let _ = writeln!(stdout, "inventory {target}: {} error(s)", errors.len());
                    ExitCode::from(1)
                }
                Err(message) => {
                    let _ = writeln!(stderr, "{message}");
                    ExitCode::from(1)
                }
            }
        }
        "inventory-scaffold" => {
            let [target, file] = extra.as_slice() else {
                let _ = writeln!(
                    stderr,
                    "usage: frost-catalog inventory-scaffold <bench target path> <FROST_BENCH_LIST output file> [--root DIR]"
                );
                return ExitCode::from(2);
            };
            match read_listing(Path::new(file))
                .and_then(|executed| bench::scaffold(&root, target, &executed))
            {
                Ok(added) => {
                    let _ = writeln!(
                        stdout,
                        "scaffolded {added} measured cases for {target} into {}",
                        bench::SIDECAR_PATH
                    );
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    let _ = writeln!(stderr, "{message}");
                    ExitCode::from(1)
                }
            }
        }
        "check" => {
            if !extra.is_empty() {
                let _ = writeln!(
                    stderr,
                    "usage: frost-catalog check [--root DIR] [--require-curated] [--require-obligations]"
                );
                return ExitCode::from(2);
            }
            let mut report = check_with_options(&root, require_obligations);
            if require_curated {
                for (id, owner) in &report.unreviewed_cases {
                    report.errors.push(format!(
                        "unreviewed case {id} in {owner} (--require-curated forbids unreviewed scaffolds)"
                    ));
                }
                for contract_id in &report.contracts_without_curated_cases {
                    report.errors.push(format!(
                        "contract {contract_id} has no curated case (--require-curated requires curated coverage)"
                    ));
                }
            }
            write_report(&report, stdout);
            if report.errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        "tags-sync" => {
            if !extra.is_empty() {
                let _ = writeln!(stderr, "usage: frost-catalog tags-sync [--root DIR]");
                return ExitCode::from(2);
            }
            match sync_workspace_tags(&root) {
                Ok((files, total)) => {
                    let _ = writeln!(
                        stdout,
                        "synced {total} tagged benchmark cases across {files} package bench-tags.json file(s)"
                    );
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    let _ = writeln!(stderr, "{message}");
                    ExitCode::from(1)
                }
            }
        }
        "scaffold" => match scaffold(&root) {
            Ok(added) => {
                let _ = writeln!(stdout, "scaffolded {added} new entries into {CATALOG_PATH}");
                ExitCode::SUCCESS
            }
            Err(message) => {
                let _ = writeln!(stderr, "{message}");
                ExitCode::from(1)
            }
        },
        _ => {
            let _ = writeln!(
                stderr,
                "usage: frost-catalog <check [--require-curated] [--require-obligations]|scaffold|inventory <target> <file>|inventory-scaffold <target> <file>|tags-sync> [--root DIR]"
            );
            ExitCode::from(2)
        }
    }
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut command = None;
    let mut root = PathBuf::from(".");
    let mut require_curated = false;
    let mut require_obligations = false;
    let mut require_runtime_tags = false;
    let mut extra = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--root" {
            root = PathBuf::from(iter.next().ok_or("--root needs a directory")?);
        } else if arg == "--require-curated" {
            require_curated = true;
        } else if arg == "--require-obligations" {
            require_obligations = true;
        } else if arg == "--require-runtime-tags" {
            require_runtime_tags = true;
        } else if command.is_none() {
            command = Some(arg.clone());
        } else {
            extra.push(arg.clone());
        }
    }
    Ok(CliArgs {
        command: command.unwrap_or_else(|| "check".to_string()),
        root,
        require_curated,
        require_obligations,
        require_runtime_tags,
        extra,
    })
}

/// Read and parse a `FROST_BENCH_LIST=1` listing file.
fn read_listing(file: &Path) -> Result<Vec<bench::Executed>, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    bench::parse_listing(&text, &TIMINGS).map_err(|errors| errors.join("\n"))
}

const ISOLATED_PILOT_TARGET: &str = "verification/criterion-pilot/benches/ordered_set.rs";

/// Return `true` when `manifest_path` exists and declares a Cargo `[workspace]` table.
fn manifest_declares_workspace(manifest_path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(manifest_path) else {
        return false;
    };
    text.lines().any(|line| {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        trimmed == "[workspace]" || trimmed.starts_with("[workspace.")
    })
}

/// Return `true` only when `root` is the Cargo workspace root (declaring
/// `[workspace]` in `root/Cargo.toml` and owning `verification/criterion-pilot/Cargo.toml`)
/// and `sidecar` contains strictly the registered isolated pilot target
/// `verification/criterion-pilot/benches/ordered_set.rs`, which intentionally
/// has no package-level `bench-tags.json` companion.
fn is_isolated_pilot_only(root: &Path, sidecar: &Json) -> bool {
    if !manifest_declares_workspace(&root.join("Cargo.toml")) {
        return false;
    }
    if !root.join("verification/criterion-pilot/Cargo.toml").is_file() {
        return false;
    }
    let Some(targets) = sidecar.get("targets").and_then(Json::as_object) else {
        return false;
    };
    targets.len() == 1 && targets.iter().all(|(t, _)| t == ISOLATED_PILOT_TARGET)
}

/// Exact comparison of one executed listing with the bench inventory sidecar
/// and required companion `bench-tags.json` (except the root isolated pilot).
#[cfg(test)]
fn inventory(root: &Path, target: &str, file: &Path) -> Result<Vec<String>, String> {
    inventory_with_options(root, target, file, false)
}

fn inventory_with_options(
    root: &Path,
    target: &str,
    file: &Path,
    require_runtime_tags: bool,
) -> Result<Vec<String>, String> {
    let executed = read_listing(file)?;
    let sidecar = bench::load_sidecar(root)?;
    let mut errors = bench::compare(&sidecar, target, &executed);
    let tags_path = root.join(bench::TAGS_SIDECAR_PATH);
    if !is_isolated_pilot_only(root, &sidecar) || tags_path.exists() {
        let tags_sidecar = bench::load_tags_sidecar(root)?;
        errors.extend(bench::compare_tags_with_options(
            &tags_sidecar,
            target,
            &executed,
            require_runtime_tags,
        ));
    }
    Ok(errors)
}

/// Regenerate `crates/*/verification/metadata/bench-tags.json` for every
/// workspace package under `crates/` that owns a `bench-inventory.json`.
fn sync_workspace_tags(root: &Path) -> Result<(usize, usize), String> {
    let mut bases = discovery::member_dirs(root)?;
    bases.sort();
    let mut files = 0usize;
    let mut total = 0usize;
    for base in &bases {
        if !base.starts_with("crates/") {
            continue;
        }
        let pkg_dir = root.join(base);
        if !pkg_dir.join(bench::SIDECAR_PATH).is_file() {
            continue;
        }
        let package = base.rsplit('/').next().unwrap_or(base.as_str());
        total += bench::sync_tags_sidecar(&pkg_dir, package)?;
        files += 1;
    }
    Ok((files, total))
}

fn write_report(report: &Report, out: &mut dyn Write) {
    let _ = writeln!(
        out,
        "discovered test functions: {}",
        report.discovered_tests
    );
    let _ = writeln!(
        out,
        "discovered benchmark targets: {}",
        report.discovered_benches
    );
    let _ = writeln!(
        out,
        "catalog cases: {} (curated {}, scaffolded {})",
        report.cases, report.curated, report.scaffolded
    );
    let _ = writeln!(
        out,
        "registered measured benchmark cases: {} (structure only; run `inventory` per target with a fresh FROST_BENCH_LIST listing for exact execution agreement)",
        report.measured_cases
    );
    let _ = writeln!(out, "contracts: {}", report.contracts);
    if report.contracts_without_curated_cases.is_empty() {
        let _ = writeln!(out, "contracts without a curated case: none");
    } else {
        let _ = writeln!(
            out,
            "contracts without a curated case ({}): {}",
            report.contracts_without_curated_cases.len(),
            report.contracts_without_curated_cases.join(", ")
        );
    }
    let _ = writeln!(
        out,
        "API obligation coverage: UNMEASURED (catalog linkage only; execution and semantic coverage need separate evidence)"
    );
    for error in &report.errors {
        let _ = writeln!(out, "error: {error}");
    }
    if report.errors.is_empty() {
        let _ = writeln!(out, "catalog: ok");
    } else {
        let _ = writeln!(out, "catalog: {} error(s)", report.errors.len());
    }
}

// ---------------------------------------------------------------- discovery

fn discover(root: &Path, isolated: &[String]) -> Result<Vec<Discovered>, String> {
    discovery::discover(root, isolated)
}

// ---------------------------------------------------------------- workspace

/// The catalogs of a repository, merged.
///
/// A catalog file lives at `<base>/verification/metadata/catalog.json`. The
/// root catalog has base `""`; each package of the root manifest may have its
/// own. `targets[].path`, `cases[].file`, `cases[].target` and `isolated[]`
/// are relative to the file's base. A contract `source` or case `provenance`
/// path names a file under the base if one exists there, and otherwise a file
/// relative to the repository root, such as a design document. Contracts and
/// case IDs share one namespace across files.
struct Workspace {
    /// Bases in ascending order; the root base `""` is first.
    bases: Vec<String>,
    /// All files merged, with base-relative paths made root-relative.
    catalog: Json,
    /// Manifests of isolated packages to discover, root-relative.
    isolated: Vec<String>,
    /// Catalog file path that declared each merged contract (aligned with `contracts[]`).
    contract_owners: Vec<String>,
    /// Catalog file path that declared each merged case (aligned with `cases[]`).
    case_owners: Vec<String>,
}

fn join_base(base: &str, path: &str) -> String {
    if base.is_empty() {
        path.to_string()
    } else {
        format!("{base}/{path}")
    }
}

/// The base that owns a root-relative path: the longest base that prefixes it.
fn owner<'a>(bases: &'a [String], path: &str) -> &'a str {
    bases
        .iter()
        .filter(|base| {
            base.is_empty()
                || path
                    .strip_prefix(base.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|base| base.len())
        .map_or("", String::as_str)
}

/// A root-relative path made relative to `base`.
fn strip_base(base: &str, path: &str) -> String {
    if base.is_empty() {
        path.to_string()
    } else {
        path.strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(path)
            .to_string()
    }
}

fn prefix_field(fields: &mut [(String, Json)], key: &str, base: &str) {
    if let Some((_, Json::Str(value))) = fields.iter_mut().find(|(k, _)| k == key) {
        *value = join_base(base, value);
    }
}

/// Resolves the leading path of a `provenance` value, or of each `;`-separated
/// part of a contract `source`. A path that names a file under the catalog's
/// base is made root-relative; any other path is already root-relative.
fn resolve_document(root: &Path, fields: &mut [(String, Json)], key: &str, base: &str) {
    if base.is_empty() {
        return;
    }
    let Some((_, Json::Str(value))) = fields.iter_mut().find(|(k, _)| k == key) else {
        return;
    };
    let parts: Vec<String> = value
        .split(';')
        .map(|part| {
            let trimmed = part.trim_start();
            let lead = &part[..part.len() - trimmed.len()];
            let path = trimmed.split_whitespace().next().unwrap_or("");
            if safe_relative(path) && root.join(base).join(path).is_file() {
                format!("{lead}{base}/{trimmed}")
            } else {
                part.to_string()
            }
        })
        .collect();
    *value = parts.join(";");
}

fn load_workspace(root: &Path, allow_missing_root: bool) -> Result<Workspace, String> {
    let mut bases = discovery::member_dirs(root)?;
    if !bases.iter().any(String::is_empty) {
        bases.insert(0, String::new());
    }
    bases.sort();
    let mut contracts = Vec::new();
    let mut contract_owners = Vec::new();
    let mut targets = Vec::new();
    let mut cases = Vec::new();
    let mut case_owners = Vec::new();
    let mut isolated = Vec::new();
    for base in &bases {
        let display = join_base(base, CATALOG_PATH);
        let text = match fs::read_to_string(root.join(&display)) {
            Ok(text) => text,
            Err(_) if !base.is_empty() || allow_missing_root => continue,
            Err(e) => return Err(format!("{display}: {e}")),
        };
        let file = Json::parse(&text).map_err(|e| format!("{display}: {e}"))?;
        let Some(object) = file.as_object() else {
            return Err(format!("{display}: catalog root must be an object"));
        };
        if file.get("schema").and_then(Json::as_str) != Some(SCHEMA) {
            return Err(format!("{display}: schema must be {SCHEMA:?}"));
        }
        let mut saw_contracts = false;
        let mut saw_targets = false;
        let mut saw_cases = false;
        for (key, value) in object {
            match key.as_str() {
                "schema" => {}
                "contracts" => {
                    saw_contracts = true;
                    let Some(items) = value.as_array() else {
                        return Err(format!("{display}: contracts must be an array"));
                    };
                    for item in items {
                        let mut item = item.clone();
                        if let Json::Object(fields) = &mut item {
                            resolve_document(root, fields, "source", base);
                        }
                        contracts.push(item);
                        contract_owners.push(display.clone());
                    }
                }
                "targets" => {
                    saw_targets = true;
                    let Some(items) = value.as_array() else {
                        return Err(format!("{display}: targets must be an array"));
                    };
                    for item in items {
                        let mut item = item.clone();
                        if let Json::Object(fields) = &mut item {
                            prefix_field(fields, "path", base);
                        }
                        targets.push(item);
                    }
                }
                "cases" => {
                    saw_cases = true;
                    let Some(items) = value.as_array() else {
                        return Err(format!("{display}: cases must be an array"));
                    };
                    for item in items {
                        let mut item = item.clone();
                        if let Json::Object(fields) = &mut item {
                            prefix_field(fields, "file", base);
                            prefix_field(fields, "target", base);
                            resolve_document(root, fields, "provenance", base);
                        }
                        cases.push(item);
                        case_owners.push(display.clone());
                    }
                }
                "isolated" => {
                    let Some(items) = value.as_array() else {
                        return Err(format!("{display}: isolated must be an array"));
                    };
                    for item in items {
                        let Some(manifest) = item.as_str().filter(|m| safe_relative(m)) else {
                            return Err(format!(
                                "{display}: isolated entries must be relative manifest paths"
                            ));
                        };
                        isolated.push(join_base(base, manifest));
                    }
                }
                other => return Err(format!("{display}: unknown top-level field {other:?}")),
            }
        }
        for (present, field) in [
            (saw_contracts, "contracts"),
            (saw_targets, "targets"),
            (saw_cases, "cases"),
        ] {
            if !present {
                return Err(format!("{display}: missing required array field {field:?}"));
            }
        }
    }
    Ok(Workspace {
        bases,
        catalog: Json::Object(vec![
            ("schema".to_string(), Json::Str(SCHEMA.to_string())),
            ("contracts".to_string(), Json::Array(contracts)),
            ("targets".to_string(), Json::Array(targets)),
            ("cases".to_string(), Json::Array(cases)),
        ]),
        isolated,
        contract_owners,
        case_owners,
    })
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

// --------------------------------------------------------------- validation

#[cfg(test)]
fn check(root: &Path) -> Report {
    check_with_options(root, false)
}

fn check_with_options(root: &Path, require_obligations: bool) -> Report {
    let mut report = Report::default();
    let workspace = match load_workspace(root, false) {
        Ok(workspace) => workspace,
        Err(message) => {
            report.errors.push(message);
            return report;
        }
    };
    let discovered = match discover(root, &workspace.isolated) {
        Ok(found) => found,
        Err(message) => {
            report.errors.push(message);
            return report;
        }
    };
    report.discovered_tests = discovered
        .iter()
        .filter(|d| d.selector.starts_with("test:"))
        .count();
    report.discovered_benches = discovered.iter().filter(|d| d.selector == "bench").count();
    let catalog = &workspace.catalog;
    validate(
        root,
        catalog,
        &workspace.contract_owners,
        &workspace.case_owners,
        &discovered,
        &mut report,
    );
    let contract_ids: BTreeSet<&str> = catalog
        .get("contracts")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.get("id").and_then(Json::as_str))
        .collect();
    // Structural check of each benchmark inventory sidecar: every discovered
    // bench target must register its measured cases with valid metadata.
    // Whether those names match what actually runs is checked per target by
    // `inventory`, which needs a fresh `FROST_BENCH_LIST=1` listing. A sidecar
    // names its targets relative to its own base.
    for base in &workspace.bases {
        let benches: Vec<&Discovered> = discovered
            .iter()
            .filter(|d| d.selector == "bench" && owner(&workspace.bases, &d.target) == base)
            .collect();
        let sidecar_path = join_base(base, bench::SIDECAR_PATH);
        if benches.is_empty() && !root.join(&sidecar_path).exists() {
            continue;
        }
        let bench_targets: BTreeSet<String> = benches
            .iter()
            .map(|d| strip_base(base, &d.target))
            .collect();
        let sidecar = match bench::load_sidecar(&root.join(base)) {
            Ok(sidecar) => sidecar,
            Err(message) => {
                report.errors.push(join_base(base, &message));
                continue;
            }
        };
        report.measured_cases += bench_targets
            .iter()
            .map(|t| {
                sidecar
                    .get("targets")
                    .and_then(|s| s.get(t))
                    .and_then(Json::as_array)
                    .map_or(0, <[Json]>::len)
            })
            .sum::<usize>();
        report.errors.extend(bench::validate_sidecar(
            &sidecar,
            &bench_targets,
            &TIMINGS,
            &STATUSES,
            &TAGS,
        ));
        let tags_path = root.join(join_base(base, bench::TAGS_SIDECAR_PATH));
        if base.starts_with("crates/") || tags_path.exists() {
            let package = base
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("workspace");
            match bench::load_tags_sidecar(&root.join(base)) {
                Ok(tags_sidecar) => {
                    report.errors.extend(bench::validate_tags_sidecar(
                        &tags_sidecar,
                        &sidecar,
                        package,
                    ));
                }
                Err(message) => {
                    report.errors.push(join_base(base, &message));
                }
            }
        }
        for discovery in &benches {
            let target = strip_base(base, &discovery.target);
            for entry in sidecar
                .get("targets")
                .and_then(|t| t.get(&target))
                .and_then(Json::as_array)
                .unwrap_or_default()
            {
                if let Some(features) = entry.get("features").and_then(Json::as_array) {
                    if features.iter().any(|f| {
                        !f.as_str().is_some_and(|s| {
                            discovery.available_features.iter().any(|known| known == s)
                        })
                    }) {
                        report.errors.push(format!(
                            "bench inventory {}: unknown feature",
                            discovery.target
                        ));
                    }
                }
                if let Some(contracts) = entry.get("contracts").and_then(Json::as_array) {
                    if contracts
                        .iter()
                        .any(|c| !c.as_str().is_some_and(|s| contract_ids.contains(s)))
                    {
                        report.errors.push(format!(
                            "bench inventory {}: unknown contract",
                            discovery.target
                        ));
                    }
                }
            }
        }
    }
    let workspace_packages: BTreeSet<String> = workspace
        .bases
        .iter()
        .filter(|b| !b.is_empty())
        .filter_map(|b| b.rsplit('/').next().map(str::to_string))
        .collect();
    validate_api_obligations(
        root,
        catalog,
        &workspace_packages,
        require_obligations,
        &mut report.errors,
    );
    validate_rewrite_catalog(root, &mut report.errors);
    report
}

const ALGEBRA_CATALOG_PATH: &str = "docs/design/algebra/catalog.json";
const REWRITE_SOURCE_PATH: &str = "crates/frost-stored/src/computed/rewrite.rs";

#[derive(Debug, PartialEq, Eq)]
struct RewriteRecord {
    id: String,
    equation: String,
    observation_profile: String,
    preconditions: String,
    proof_summary: String,
    counterexample: String,
    fallback: String,
}

fn extract_str_lit(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(expr_lit) => match &expr_lit.lit {
            syn::Lit::Str(s) => Some(s.value()),
            _ => None,
        },
        Expr::Group(g) => extract_str_lit(&g.expr),
        _ => None,
    }
}

fn extract_profile_variant(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(p) => p.path.segments.last().map(|seg| seg.ident.to_string()),
        Expr::Group(g) => extract_profile_variant(&g.expr),
        _ => None,
    }
}

fn parse_rust_rewrite_contracts(source: &str) -> Result<Vec<RewriteRecord>, String> {
    let file = syn::parse_file(source)
        .map_err(|e| format!("{REWRITE_SOURCE_PATH}: failed to parse Rust AST: {e}"))?;
    let mut found_const = false;
    let mut out = Vec::new();
    for item in &file.items {
        let Item::Const(c) = item else { continue };
        if c.ident != "REWRITE_CONTRACTS" {
            continue;
        }
        found_const = true;
        let array_expr = match c.expr.as_ref() {
            Expr::Reference(r) => r.expr.as_ref(),
            other => other,
        };
        let Expr::Array(arr) = array_expr else {
            return Err(format!(
                "{REWRITE_SOURCE_PATH}: REWRITE_CONTRACTS must be a slice array literal"
            ));
        };
        for (idx, elem) in arr.elems.iter().enumerate() {
            let Expr::Struct(st) = elem else {
                return Err(format!(
                    "{REWRITE_SOURCE_PATH}: REWRITE_CONTRACTS[{idx}] must be a struct literal"
                ));
            };
            let mut id = None;
            let mut equation = None;
            let mut observation_profile = None;
            let mut preconditions = None;
            let mut proof_summary = None;
            let mut counterexample = None;
            let mut fallback = None;
            for field in &st.fields {
                let syn::Member::Named(name) = &field.member else {
                    continue;
                };
                match name.to_string().as_str() {
                    "id" => id = extract_str_lit(&field.expr),
                    "equation" => equation = extract_str_lit(&field.expr),
                    "observation_profile" => {
                        observation_profile = extract_profile_variant(&field.expr);
                    }
                    "preconditions" => preconditions = extract_str_lit(&field.expr),
                    "proof_summary" => proof_summary = extract_str_lit(&field.expr),
                    "counterexample" => counterexample = extract_str_lit(&field.expr),
                    "fallback" => fallback = extract_str_lit(&field.expr),
                    _ => {}
                }
            }
            let req = |opt: Option<String>, field_name: &str| -> Result<String, String> {
                opt.ok_or_else(|| {
                    format!(
                        "{REWRITE_SOURCE_PATH}: REWRITE_CONTRACTS[{idx}] missing or non-literal field {field_name:?}"
                    )
                })
            };
            out.push(RewriteRecord {
                id: req(id, "id")?,
                equation: req(equation, "equation")?,
                observation_profile: req(observation_profile, "observation_profile")?,
                preconditions: req(preconditions, "preconditions")?,
                proof_summary: req(proof_summary, "proof_summary")?,
                counterexample: req(counterexample, "counterexample")?,
                fallback: req(fallback, "fallback")?,
            });
        }
    }
    if !found_const {
        return Err(format!(
            "{REWRITE_SOURCE_PATH}: missing pub const REWRITE_CONTRACTS"
        ));
    }
    Ok(out)
}

fn validate_rewrite_catalog_contents(
    catalog_text: &str,
    rust_source: &str,
    errors: &mut Vec<String>,
) {
    let rust_records = match parse_rust_rewrite_contracts(rust_source) {
        Ok(records) => records,
        Err(e) => {
            errors.push(e);
            return;
        }
    };
    let catalog_json = match Json::parse(catalog_text) {
        Ok(parsed) => parsed,
        Err(e) => {
            errors.push(format!("{ALGEBRA_CATALOG_PATH}: {e}"));
            return;
        }
    };
    let Some(rewrites_arr) = catalog_json.get("rewrites").and_then(Json::as_array) else {
        errors.push(format!(
            "{ALGEBRA_CATALOG_PATH}: missing or non-array \"rewrites\" field"
        ));
        return;
    };

    let mut rust_by_id: BTreeMap<String, &RewriteRecord> = BTreeMap::new();
    for rec in &rust_records {
        if rust_by_id.insert(rec.id.clone(), rec).is_some() {
            errors.push(format!(
                "{REWRITE_SOURCE_PATH}: duplicate rewrite contract id {:?}",
                rec.id
            ));
        }
    }

    let mut json_by_id: BTreeMap<String, RewriteRecord> = BTreeMap::new();
    for (idx, item) in rewrites_arr.iter().enumerate() {
        let str_field = |key: &str| -> Option<String> {
            item.get(key).and_then(Json::as_str).map(str::to_string)
        };
        let Some(id) = str_field("id") else {
            errors.push(format!(
                "{ALGEBRA_CATALOG_PATH}: rewrites[{idx}] missing string \"id\""
            ));
            continue;
        };
        let fields = [
            ("equation", str_field("equation")),
            ("observation_profile", str_field("observation_profile")),
            ("preconditions", str_field("preconditions")),
            ("proof_summary", str_field("proof_summary")),
            ("counterexample", str_field("counterexample")),
            ("fallback", str_field("fallback")),
        ];
        let mut missing = false;
        for (name, val) in &fields {
            if val.is_none() {
                errors.push(format!(
                    "{ALGEBRA_CATALOG_PATH}: rewrite {id:?} missing string field {name:?}"
                ));
                missing = true;
            }
        }
        if missing {
            continue;
        }
        let rec = RewriteRecord {
            id: id.clone(),
            equation: fields[0].1.clone().unwrap(),
            observation_profile: fields[1].1.clone().unwrap(),
            preconditions: fields[2].1.clone().unwrap(),
            proof_summary: fields[3].1.clone().unwrap(),
            counterexample: fields[4].1.clone().unwrap(),
            fallback: fields[5].1.clone().unwrap(),
        };
        if json_by_id.insert(id.clone(), rec).is_some() {
            errors.push(format!(
                "{ALGEBRA_CATALOG_PATH}: duplicate rewrite id {id:?}"
            ));
        }
    }

    for (id, rust_rec) in &rust_by_id {
        let Some(json_rec) = json_by_id.get(id) else {
            errors.push(format!(
                "{ALGEBRA_CATALOG_PATH}: missing rewrite entry for Rust REWRITE_CONTRACTS id {id:?}"
            ));
            continue;
        };
        for (field_name, rust_val, json_val) in [
            ("equation", &rust_rec.equation, &json_rec.equation),
            (
                "observation_profile",
                &rust_rec.observation_profile,
                &json_rec.observation_profile,
            ),
            (
                "preconditions",
                &rust_rec.preconditions,
                &json_rec.preconditions,
            ),
            (
                "proof_summary",
                &rust_rec.proof_summary,
                &json_rec.proof_summary,
            ),
            (
                "counterexample",
                &rust_rec.counterexample,
                &json_rec.counterexample,
            ),
            ("fallback", &rust_rec.fallback, &json_rec.fallback),
        ] {
            if rust_val != json_val {
                errors.push(format!(
                    "{ALGEBRA_CATALOG_PATH}: rewrite {id:?} field {field_name:?} disagrees with {REWRITE_SOURCE_PATH} (catalog={json_val:?}, rust={rust_val:?})"
                ));
            }
        }
    }
    for id in json_by_id.keys() {
        if !rust_by_id.contains_key(id) {
            errors.push(format!(
                "{ALGEBRA_CATALOG_PATH}: extra rewrite id {id:?} not present in {REWRITE_SOURCE_PATH} REWRITE_CONTRACTS"
            ));
        }
    }
}

fn validate_rewrite_catalog(root: &Path, errors: &mut Vec<String>) {
    let catalog_path = root.join(ALGEBRA_CATALOG_PATH);
    let source_path = root.join(REWRITE_SOURCE_PATH);
    let has_catalog = catalog_path.is_file();
    let has_source = source_path.is_file();
    if !has_catalog && !has_source {
        return;
    }
    if has_source && !has_catalog {
        errors.push(format!(
            "rewrite catalog missing: {ALGEBRA_CATALOG_PATH} required alongside {REWRITE_SOURCE_PATH}"
        ));
        return;
    }
    if !has_source {
        errors.push(format!(
            "rewrite source missing: {REWRITE_SOURCE_PATH} required alongside {ALGEBRA_CATALOG_PATH}"
        ));
        return;
    }
    let catalog_text = match fs::read_to_string(&catalog_path) {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("{ALGEBRA_CATALOG_PATH}: {e}"));
            return;
        }
    };
    let rust_source = match fs::read_to_string(&source_path) {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("{REWRITE_SOURCE_PATH}: {e}"));
            return;
        }
    };
    validate_rewrite_catalog_contents(&catalog_text, &rust_source, errors);
}

const API_OBLIGATIONS_DIR: &str = "verification/crate-standards-validation/api-obligations";
const API_OBLIGATIONS_INDEX_SCHEMA: &str = "frost-api-obligations-index/v1";
const API_OBLIGATIONS_PKG_SCHEMA: &str = "frost-api-obligations/v1";

fn json_usize(value: Option<&Json>) -> Option<usize> {
    match value {
        Some(Json::Int(n)) if *n >= 0 => usize::try_from(*n).ok(),
        _ => None,
    }
}

fn json_bool(value: Option<&Json>) -> Option<bool> {
    match value {
        Some(Json::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn validate_api_obligations(
    root: &Path,
    catalog: &Json,
    workspace_packages: &BTreeSet<String>,
    require_obligations: bool,
    errors: &mut Vec<String>,
) {
    let ob_dir = root.join(API_OBLIGATIONS_DIR);
    let idx_path = ob_dir.join("index.json");
    let idx_rel = format!("{API_OBLIGATIONS_DIR}/index.json");
    if !idx_path.exists() {
        if require_obligations {
            errors.push(format!("missing required api-obligations index: {idx_rel}"));
        }
        return;
    }
    let idx_text = match fs::read_to_string(&idx_path) {
        Ok(text) => text,
        Err(e) => {
            errors.push(format!("{idx_rel}: {e}"));
            return;
        }
    };
    let idx = match Json::parse(&idx_text) {
        Ok(json) => json,
        Err(e) => {
            errors.push(format!("{idx_rel}: {e}"));
            return;
        }
    };
    if idx.get("schema").and_then(Json::as_str) != Some(API_OBLIGATIONS_INDEX_SCHEMA) {
        errors.push(format!(
            "{idx_rel}: schema must be {API_OBLIGATIONS_INDEX_SCHEMA:?}"
        ));
    }
    let status_vocab: BTreeSet<&str> = idx
        .get("status_vocabulary")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    if status_vocab.is_empty() {
        errors.push(format!(
            "{idx_rel}: status_vocabulary must be a non-empty array"
        ));
    }
    let evidence_vocab: BTreeSet<&str> = idx
        .get("evidence_types")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    if evidence_vocab.is_empty() {
        errors.push(format!(
            "{idx_rel}: evidence_types must be a non-empty array"
        ));
    }
    let Some(packages) = idx.get("packages").and_then(Json::as_array) else {
        errors.push(format!("{idx_rel}: packages must be an array"));
        return;
    };

    let contract_ids: BTreeSet<&str> = catalog
        .get("contracts")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.get("id").and_then(Json::as_str))
        .collect();
    let case_meta_by_id: BTreeMap<&str, (String, String, String)> = catalog
        .get("cases")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            let id = c.get("id").and_then(Json::as_str)?;
            let target = c.get("target").and_then(Json::as_str)?;
            let selector = c.get("selector").and_then(Json::as_str)?;
            let (pkg_name, rel_target) = target
                .strip_prefix("crates/")
                .and_then(|rest| rest.split_once('/'))
                .map_or_else(
                    || ("workspace".to_string(), target.to_string()),
                    |(pkg, rel)| (pkg.to_string(), rel.to_string()),
                );
            Some((id, (pkg_name, rel_target, selector.to_string())))
        })
        .collect();

    let mut indexed_packages: BTreeSet<String> = BTreeSet::new();
    let mut seen_ob_ids: BTreeSet<String> = BTreeSet::new();
    let mut all_pkgs = 0usize;
    let mut all_obs = 0usize;
    let mut all_counts = [0usize; 5]; // covered, partial, uncovered, waived, not_applicable
    let mut pub_pkgs = 0usize;
    let mut pub_obs = 0usize;
    let mut pub_counts = [0usize; 5];

    for entry in packages {
        let Some(pkg) = entry.get("package").and_then(Json::as_str) else {
            errors.push(format!(
                "{idx_rel}: package entry missing string field \"package\""
            ));
            continue;
        };
        if !indexed_packages.insert(pkg.to_string()) {
            errors.push(format!("{idx_rel}: duplicate package {pkg:?}"));
            continue;
        }
        let Some(file) = entry
            .get("file")
            .and_then(Json::as_str)
            .filter(|f| safe_relative(f))
        else {
            errors.push(format!(
                "{idx_rel}: package {pkg} missing safe relative \"file\""
            ));
            continue;
        };
        let Some(pub_credit) = json_bool(entry.get("public_library_credit")) else {
            errors.push(format!(
                "{idx_rel}: package {pkg} missing boolean \"public_library_credit\""
            ));
            continue;
        };
        let pkg_rel = format!("{API_OBLIGATIONS_DIR}/{file}");
        let pkg_text = match fs::read_to_string(ob_dir.join(file)) {
            Ok(text) => text,
            Err(e) => {
                errors.push(format!("{pkg_rel}: {e}"));
                continue;
            }
        };
        let pkg_json = match Json::parse(&pkg_text) {
            Ok(json) => json,
            Err(e) => {
                errors.push(format!("{pkg_rel}: {e}"));
                continue;
            }
        };
        if pkg_json.get("schema").and_then(Json::as_str) != Some(API_OBLIGATIONS_PKG_SCHEMA) {
            errors.push(format!(
                "{pkg_rel}: schema must be {API_OBLIGATIONS_PKG_SCHEMA:?}"
            ));
        }
        if pkg_json.get("package").and_then(Json::as_str) != Some(pkg) {
            errors.push(format!("{pkg_rel}: package field must match {pkg:?}"));
        }
        if json_bool(pkg_json.get("public_library_credit")) != Some(pub_credit) {
            errors.push(format!(
                "{pkg_rel}: public_library_credit must match index entry ({pub_credit})"
            ));
        }
        for forbidden in ["summary", "reviewed_base"] {
            if pkg_json.get(forbidden).is_some() {
                errors.push(format!(
                    "{pkg_rel}: legacy top-level field {forbidden:?} is forbidden in {API_OBLIGATIONS_PKG_SCHEMA}"
                ));
            }
        }
        for req in [
            "crate_name",
            "tier",
            "role",
            "catalog_path",
            "baseline_pin",
            "catalog_summary",
            "status_counts",
            "obligations",
        ] {
            if pkg_json.get(req).is_none() {
                errors.push(format!("{pkg_rel}: missing required field {req:?}"));
            }
        }
        let Some(obs) = pkg_json.get("obligations").and_then(Json::as_array) else {
            errors.push(format!("{pkg_rel}: obligations must be an array"));
            continue;
        };
        let mut pkg_counts = [0usize; 5];
        for ob in obs {
            let ob_id = ob
                .get("obligation_id")
                .and_then(Json::as_str)
                .unwrap_or("<missing>");
            if ob_id == "<missing>" || !seen_ob_ids.insert(ob_id.to_string()) {
                errors.push(format!(
                    "{pkg_rel}: missing or duplicate obligation_id {ob_id:?}"
                ));
            }
            for req in [
                "item_path",
                "implementation_path",
                "promise",
                "category",
                "contract_id",
                "contract_source",
                "profile",
                "target",
                "status",
                "evidence",
            ] {
                if ob.get(req).is_none() {
                    errors.push(format!(
                        "{pkg_rel}: obligation {ob_id} missing required field {req:?}"
                    ));
                }
            }
            if let Some(cid) = ob.get("contract_id").and_then(Json::as_str) {
                if !contract_ids.contains(cid) {
                    errors.push(format!(
                        "{pkg_rel}: obligation {ob_id} references unknown contract_id {cid:?}"
                    ));
                }
            }
            let status = ob.get("status").and_then(Json::as_str).unwrap_or("");
            if status_vocab.contains(status) {
                match status {
                    "covered" => pkg_counts[0] += 1,
                    "partial" => pkg_counts[1] += 1,
                    "uncovered" => pkg_counts[2] += 1,
                    "waived" => pkg_counts[3] += 1,
                    "not-applicable" => pkg_counts[4] += 1,
                    _ => {}
                }
            } else {
                errors.push(format!(
                    "{pkg_rel}: obligation {ob_id} has unknown status {status:?}"
                ));
            }
            match ob.get("evidence") {
                Some(Json::Array(evidence)) => {
                    if status == "covered" && evidence.is_empty() {
                        errors.push(format!(
                            "{pkg_rel}: covered obligation {ob_id} must have non-empty evidence array"
                        ));
                    }
                    for ev in evidence {
                        if ev.as_object().is_none() {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} evidence entry must be an object"
                            ));
                            continue;
                        }
                        for forbidden in [
                            "cargo_target",
                            "evidence_kind",
                            "observed_run",
                            "oracle",
                            "required_features",
                        ] {
                            if ev.get(forbidden).is_some() {
                                errors.push(format!(
                                    "{pkg_rel}: obligation {ob_id} evidence uses forbidden legacy field {forbidden:?}"
                                ));
                            }
                        }
                        for req in [
                            "case_id",
                            "package",
                            "target",
                            "selector",
                            "evidence_type",
                            "assertion_location",
                            "oracle_and_bound",
                            "features",
                            "cfg",
                            "run_receipt",
                        ] {
                            if ev.get(req).is_none() {
                                errors.push(format!(
                                    "{pkg_rel}: obligation {ob_id} evidence missing required field {req:?}"
                                ));
                            }
                        }
                        match ev.get("evidence_type").and_then(Json::as_str) {
                            Some(et) if !et.is_empty() => {
                                if !evidence_vocab.contains(et) {
                                    errors.push(format!(
                                        "{pkg_rel}: obligation {ob_id} has unknown evidence_type {et:?}"
                                    ));
                                }
                            }
                            _ => {
                                errors.push(format!(
                                    "{pkg_rel}: obligation {ob_id} evidence_type must be a non-empty string"
                                ));
                            }
                        }
                        let Some(cid) = ev
                            .get("case_id")
                            .and_then(Json::as_str)
                            .filter(|s| !s.is_empty())
                        else {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} evidence case_id must be a non-empty string"
                            ));
                            continue;
                        };
                        let Some((exp_pkg, exp_target, exp_selector)) = case_meta_by_id.get(cid)
                        else {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} references unknown case_id {cid:?}"
                            ));
                            continue;
                        };
                        let ev_pkg = ev.get("package").and_then(Json::as_str);
                        if ev_pkg != Some(exp_pkg.as_str()) {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} evidence {cid} package {ev_pkg:?} disagrees with catalog package {exp_pkg:?}"
                            ));
                        }
                        let ev_target = ev.get("target").and_then(Json::as_str);
                        if ev_target != Some(exp_target.as_str()) {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} evidence {cid} target {ev_target:?} disagrees with catalog target {exp_target:?}"
                            ));
                        }
                        let ev_selector = ev.get("selector").and_then(Json::as_str);
                        if ev_selector != Some(exp_selector.as_str()) {
                            errors.push(format!(
                                "{pkg_rel}: obligation {ob_id} evidence {cid} selector {ev_selector:?} disagrees with catalog selector {exp_selector:?}"
                            ));
                        }
                    }
                }
                Some(_) => {
                    errors.push(format!(
                        "{pkg_rel}: obligation {ob_id} field \"evidence\" must be an array"
                    ));
                }
                None => {}
            }
        }
        if let Some(declared) = pkg_json.get("status_counts") {
            let names = [
                "covered",
                "partial",
                "uncovered",
                "waived",
                "not_applicable",
            ];
            for (slot, name) in names.iter().enumerate() {
                if json_usize(declared.get(name)) != Some(pkg_counts[slot]) {
                    errors.push(format!(
                        "{pkg_rel}: status_counts.{name} is {:?}, expected {}",
                        declared.get(name),
                        pkg_counts[slot]
                    ));
                }
            }
        }
        all_pkgs += 1;
        all_obs += obs.len();
        for i in 0..5 {
            all_counts[i] += pkg_counts[i];
        }
        if pub_credit {
            pub_pkgs += 1;
            pub_obs += obs.len();
            for i in 0..5 {
                pub_counts[i] += pkg_counts[i];
            }
        }
    }

    for ws_pkg in workspace_packages {
        if !indexed_packages.contains(ws_pkg) {
            errors.push(format!(
                "{idx_rel}: missing workspace package {ws_pkg:?} in api-obligations index"
            ));
        }
    }

    let check_summary = |field: &str,
                         exp_pkgs: usize,
                         exp_obs: usize,
                         exp_counts: [usize; 5],
                         errors: &mut Vec<String>| {
        let Some(summary) = idx.get(field) else {
            errors.push(format!("{idx_rel}: missing materialized summary {field:?}"));
            return;
        };
        let checks = [
            ("total_packages", exp_pkgs),
            ("total_obligations", exp_obs),
            ("covered", exp_counts[0]),
            ("partial", exp_counts[1]),
            ("uncovered", exp_counts[2]),
            ("waived", exp_counts[3]),
            ("not_applicable", exp_counts[4]),
        ];
        for (k, expected) in checks {
            if json_usize(summary.get(k)) != Some(expected) {
                errors.push(format!(
                    "{idx_rel}: {field}.{k} is {:?}, expected {expected}",
                    summary.get(k)
                ));
            }
        }
    };
    check_summary(
        "all_packages_summary",
        all_pkgs,
        all_obs,
        all_counts,
        errors,
    );
    check_summary(
        "public_library_summary",
        pub_pkgs,
        pub_obs,
        pub_counts,
        errors,
    );
}

struct ParsedSource {
    /// Maps each resolvable `fn:` name (qualified or bare) to every enclosing
    /// structural `cfg` string (`""` means unconditional).
    fn_cfgs: BTreeMap<String, Vec<String>>,
    /// Number of distinct definitions per bare function name (count > 1 is ambiguous).
    fn_bare_counts: BTreeMap<String, usize>,
    /// Maps each code string literal to every enclosing structural `cfg` string.
    str_literals: BTreeMap<String, Vec<String>>,
}

impl ParsedSource {
    fn parse(text: &str) -> Option<Self> {
        let parsed = syn::parse_file(text).ok()?;
        let mut fn_cfgs = BTreeMap::new();
        let mut fn_bare_counts = BTreeMap::new();
        let mut str_literals = BTreeMap::new();
        collect_fn_names(&parsed.items, &[], &[], &mut fn_cfgs, &mut fn_bare_counts);
        collect_code_str_literals(&parsed.items, &[], &mut str_literals);
        Some(Self {
            fn_cfgs,
            fn_bare_counts,
            str_literals,
        })
    }
}

fn cfg_tokens_definitely_false(tokens: TokenStream) -> bool {
    let trimmed = tokens.to_string();
    if trimmed == "false" {
        return true;
    }
    if let Ok(meta) = syn::parse2::<Meta>(tokens) {
        return cfg_meta_definitely_false(&meta);
    }
    false
}

fn cfg_meta_definitely_false(meta: &Meta) -> bool {
    match meta {
        Meta::Path(p) => p.is_ident("false"),
        Meta::List(list) if list.path.is_ident("any") => {
            let inner = list.tokens.to_string();
            if inner.trim().is_empty() || inner.trim() == "false" {
                return true;
            }
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            nested.is_empty() || nested.iter().all(cfg_meta_definitely_false)
        }
        Meta::List(list) if list.path.is_ident("all") => {
            if list
                .tokens
                .to_string()
                .split(',')
                .any(|part| part.trim() == "false")
            {
                return true;
            }
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            nested.iter().any(cfg_meta_definitely_false)
        }
        Meta::List(list) if list.path.is_ident("not") => {
            let inner = list.tokens.to_string();
            if inner.trim() == "true" {
                return true;
            }
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            nested.len() == 1
                && nested.first().is_some_and(|inner| match inner {
                    Meta::Path(p) => p.is_ident("true"),
                    Meta::List(l) if l.path.is_ident("all") => l
                        .parse_args_with(
                            syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
                        )
                        .is_ok_and(|n| n.is_empty()),
                    _ => false,
                })
        }
        _ => false,
    }
}

fn has_disabled_cfg(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("cfg") {
            return false;
        }
        match &attr.meta {
            Meta::List(list) => cfg_tokens_definitely_false(list.tokens.clone()),
            _ => false,
        }
    })
}

fn token_group_is_disabled_cfg(group: &proc_macro2::Group) -> bool {
    let Ok(meta) = syn::parse2::<Meta>(group.stream()) else {
        return false;
    };
    let Meta::List(list) = meta else {
        return false;
    };
    if !list.path.is_ident("cfg") {
        return false;
    }
    cfg_tokens_definitely_false(list.tokens)
}

fn extend_cfgs(enclosing: &[String], attrs: &[Attribute]) -> Vec<String> {
    let mut combined = enclosing.to_vec();
    for attr in attrs {
        if attr.path().is_ident("cfg") {
            combined.push(attr.meta.to_token_stream().to_string());
        }
    }
    combined
}

fn join_cfgs(cfgs: &[String]) -> String {
    cfgs.join("; ")
}

fn record_fn_name(
    ident: &str,
    modules: &[String],
    cfgs: &[String],
    fn_cfgs: &mut BTreeMap<String, Vec<String>>,
    fn_bare_counts: &mut BTreeMap<String, usize>,
) {
    let cfg_label = join_cfgs(cfgs);
    if !modules.is_empty() {
        fn_cfgs
            .entry(format!("{}::{ident}", modules.join("::")))
            .or_default()
            .push(cfg_label.clone());
    }
    fn_cfgs
        .entry(ident.to_string())
        .or_default()
        .push(cfg_label);
    *fn_bare_counts.entry(ident.to_string()).or_insert(0) += 1;
}

fn collect_fn_names(
    items: &[Item],
    modules: &[String],
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
    bare_counts: &mut BTreeMap<String, usize>,
) {
    for item in items {
        match item {
            Item::Fn(f) => {
                if has_disabled_cfg(&f.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &f.attrs);
                let ident = f.sig.ident.to_string();
                record_fn_name(&ident, modules, &cfgs, out, bare_counts);
                collect_fn_names_from_stmts(&f.block.stmts, modules, &cfgs, out, bare_counts);
            }
            Item::Mod(m) => {
                if has_disabled_cfg(&m.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &m.attrs);
                if let Some((_, nested)) = &m.content {
                    let mut next = modules.to_vec();
                    next.push(m.ident.to_string());
                    collect_fn_names(nested, &next, &cfgs, out, bare_counts);
                }
            }
            Item::Impl(imp) => {
                if has_disabled_cfg(&imp.attrs) {
                    continue;
                }
                let imp_cfgs = extend_cfgs(enclosing_cfgs, &imp.attrs);
                for impl_item in &imp.items {
                    if let ImplItem::Fn(f) = impl_item {
                        if has_disabled_cfg(&f.attrs) {
                            continue;
                        }
                        let cfgs = extend_cfgs(&imp_cfgs, &f.attrs);
                        let ident = f.sig.ident.to_string();
                        record_fn_name(&ident, modules, &cfgs, out, bare_counts);
                        collect_fn_names_from_stmts(
                            &f.block.stmts,
                            modules,
                            &cfgs,
                            out,
                            bare_counts,
                        );
                    }
                }
            }
            Item::Trait(tr) => {
                if has_disabled_cfg(&tr.attrs) {
                    continue;
                }
                let tr_cfgs = extend_cfgs(enclosing_cfgs, &tr.attrs);
                for trait_item in &tr.items {
                    if let TraitItem::Fn(f) = trait_item {
                        if has_disabled_cfg(&f.attrs) {
                            continue;
                        }
                        let cfgs = extend_cfgs(&tr_cfgs, &f.attrs);
                        let ident = f.sig.ident.to_string();
                        record_fn_name(&ident, modules, &cfgs, out, bare_counts);
                        if let Some(block) = &f.default {
                            collect_fn_names_from_stmts(
                                &block.stmts,
                                modules,
                                &cfgs,
                                out,
                                bare_counts,
                            );
                        }
                    }
                }
            }
            Item::Const(c) => {
                if has_disabled_cfg(&c.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &c.attrs);
                if let Expr::Block(b) = &*c.expr {
                    if !has_disabled_cfg(&b.attrs) {
                        let b_cfgs = extend_cfgs(&cfgs, &b.attrs);
                        collect_fn_names_from_stmts(
                            &b.block.stmts,
                            modules,
                            &b_cfgs,
                            out,
                            bare_counts,
                        );
                    }
                }
            }
            Item::Static(s) => {
                if has_disabled_cfg(&s.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &s.attrs);
                if let Expr::Block(b) = &*s.expr {
                    if !has_disabled_cfg(&b.attrs) {
                        let b_cfgs = extend_cfgs(&cfgs, &b.attrs);
                        collect_fn_names_from_stmts(
                            &b.block.stmts,
                            modules,
                            &b_cfgs,
                            out,
                            bare_counts,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_fn_names_from_stmts(
    stmts: &[Stmt],
    modules: &[String],
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
    bare_counts: &mut BTreeMap<String, usize>,
) {
    for stmt in stmts {
        if let Stmt::Item(item) = stmt {
            collect_fn_names(
                std::slice::from_ref(item),
                modules,
                enclosing_cfgs,
                out,
                bare_counts,
            );
        }
    }
}

fn collect_code_str_literals(
    items: &[Item],
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
) {
    for item in items {
        match item {
            Item::Fn(f) => {
                if has_disabled_cfg(&f.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &f.attrs);
                collect_str_literals_from_stmts(&f.block.stmts, &cfgs, out);
            }
            Item::Const(c) => {
                if has_disabled_cfg(&c.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &c.attrs);
                collect_str_literals_from_expr(&c.expr, &cfgs, out);
            }
            Item::Static(s) => {
                if has_disabled_cfg(&s.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &s.attrs);
                collect_str_literals_from_expr(&s.expr, &cfgs, out);
            }
            Item::Mod(m) => {
                if has_disabled_cfg(&m.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &m.attrs);
                if let Some((_, nested)) = &m.content {
                    collect_code_str_literals(nested, &cfgs, out);
                }
            }
            Item::Impl(imp) => {
                if has_disabled_cfg(&imp.attrs) {
                    continue;
                }
                let imp_cfgs = extend_cfgs(enclosing_cfgs, &imp.attrs);
                for impl_item in &imp.items {
                    match impl_item {
                        ImplItem::Fn(f) => {
                            if has_disabled_cfg(&f.attrs) {
                                continue;
                            }
                            let cfgs = extend_cfgs(&imp_cfgs, &f.attrs);
                            collect_str_literals_from_stmts(&f.block.stmts, &cfgs, out);
                        }
                        ImplItem::Const(c) => {
                            if has_disabled_cfg(&c.attrs) {
                                continue;
                            }
                            let cfgs = extend_cfgs(&imp_cfgs, &c.attrs);
                            collect_str_literals_from_expr(&c.expr, &cfgs, out);
                        }
                        _ => {}
                    }
                }
            }
            Item::Trait(tr) => {
                if has_disabled_cfg(&tr.attrs) {
                    continue;
                }
                let tr_cfgs = extend_cfgs(enclosing_cfgs, &tr.attrs);
                for trait_item in &tr.items {
                    match trait_item {
                        TraitItem::Fn(f) => {
                            if has_disabled_cfg(&f.attrs) {
                                continue;
                            }
                            let cfgs = extend_cfgs(&tr_cfgs, &f.attrs);
                            if let Some(block) = &f.default {
                                collect_str_literals_from_stmts(&block.stmts, &cfgs, out);
                            }
                        }
                        TraitItem::Const(c) => {
                            if has_disabled_cfg(&c.attrs) {
                                continue;
                            }
                            let cfgs = extend_cfgs(&tr_cfgs, &c.attrs);
                            if let Some((_, expr)) = &c.default {
                                collect_str_literals_from_expr(expr, &cfgs, out);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Item::Macro(m) if !m.mac.path.is_ident("macro_rules") => {
                if has_disabled_cfg(&m.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &m.attrs);
                collect_str_literals_from_macro_tokens(m.mac.tokens.clone(), &cfgs, out);
            }
            _ => {}
        }
    }
}

fn collect_str_literals_from_stmts(
    stmts: &[Stmt],
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Item(item) => {
                collect_code_str_literals(std::slice::from_ref(item), enclosing_cfgs, out);
            }
            Stmt::Local(local) => {
                if has_disabled_cfg(&local.attrs) {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &local.attrs);
                if let Some(init) = &local.init {
                    collect_str_literals_from_expr(&init.expr, &cfgs, out);
                    if let Some((_, diverge)) = &init.diverge {
                        collect_str_literals_from_expr(diverge, &cfgs, out);
                    }
                }
            }
            Stmt::Expr(expr, _) => {
                collect_str_literals_from_expr(expr, enclosing_cfgs, out);
            }
            Stmt::Macro(m) => {
                if has_disabled_cfg(&m.attrs) || m.mac.path.is_ident("macro_rules") {
                    continue;
                }
                let cfgs = extend_cfgs(enclosing_cfgs, &m.attrs);
                collect_str_literals_from_macro_tokens(m.mac.tokens.clone(), &cfgs, out);
            }
        }
    }
}

fn expr_attrs(expr: &Expr) -> &[Attribute] {
    match expr {
        Expr::Array(e) => &e.attrs,
        Expr::Assign(e) => &e.attrs,
        Expr::Async(e) => &e.attrs,
        Expr::Await(e) => &e.attrs,
        Expr::Binary(e) => &e.attrs,
        Expr::Block(e) => &e.attrs,
        Expr::Break(e) => &e.attrs,
        Expr::Call(e) => &e.attrs,
        Expr::Cast(e) => &e.attrs,
        Expr::Closure(e) => &e.attrs,
        Expr::Const(e) => &e.attrs,
        Expr::Continue(e) => &e.attrs,
        Expr::Field(e) => &e.attrs,
        Expr::ForLoop(e) => &e.attrs,
        Expr::Group(e) => &e.attrs,
        Expr::If(e) => &e.attrs,
        Expr::Index(e) => &e.attrs,
        Expr::Infer(e) => &e.attrs,
        Expr::Let(e) => &e.attrs,
        Expr::Lit(e) => &e.attrs,
        Expr::Loop(e) => &e.attrs,
        Expr::Macro(e) => &e.attrs,
        Expr::Match(e) => &e.attrs,
        Expr::MethodCall(e) => &e.attrs,
        Expr::Paren(e) => &e.attrs,
        Expr::Path(e) => &e.attrs,
        Expr::Range(e) => &e.attrs,
        Expr::RawAddr(e) => &e.attrs,
        Expr::Reference(e) => &e.attrs,
        Expr::Repeat(e) => &e.attrs,
        Expr::Return(e) => &e.attrs,
        Expr::Struct(e) => &e.attrs,
        Expr::Try(e) => &e.attrs,
        Expr::TryBlock(e) => &e.attrs,
        Expr::Tuple(e) => &e.attrs,
        Expr::Unary(e) => &e.attrs,
        Expr::Unsafe(e) => &e.attrs,
        Expr::While(e) => &e.attrs,
        Expr::Yield(e) => &e.attrs,
        _ => &[],
    }
}

fn collect_str_literals_from_expr(
    expr: &Expr,
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
) {
    let attrs = expr_attrs(expr);
    if has_disabled_cfg(attrs) {
        return;
    }
    let cfgs = extend_cfgs(enclosing_cfgs, attrs);
    match expr {
        Expr::Array(e) => {
            for elem in &e.elems {
                collect_str_literals_from_expr(elem, &cfgs, out);
            }
        }
        Expr::Assign(e) => {
            collect_str_literals_from_expr(&e.left, &cfgs, out);
            collect_str_literals_from_expr(&e.right, &cfgs, out);
        }
        Expr::Async(e) => collect_str_literals_from_stmts(&e.block.stmts, &cfgs, out),
        Expr::Await(e) => collect_str_literals_from_expr(&e.base, &cfgs, out),
        Expr::Binary(e) => {
            collect_str_literals_from_expr(&e.left, &cfgs, out);
            collect_str_literals_from_expr(&e.right, &cfgs, out);
        }
        Expr::Block(e) => collect_str_literals_from_stmts(&e.block.stmts, &cfgs, out),
        Expr::Break(e) => {
            if let Some(val) = &e.expr {
                collect_str_literals_from_expr(val, &cfgs, out);
            }
        }
        Expr::Call(e) => {
            collect_str_literals_from_expr(&e.func, &cfgs, out);
            for arg in &e.args {
                collect_str_literals_from_expr(arg, &cfgs, out);
            }
        }
        Expr::Cast(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Closure(e) => collect_str_literals_from_expr(&e.body, &cfgs, out),
        Expr::Const(e) => collect_str_literals_from_stmts(&e.block.stmts, &cfgs, out),
        Expr::Field(e) => collect_str_literals_from_expr(&e.base, &cfgs, out),
        Expr::ForLoop(e) => {
            collect_str_literals_from_expr(&e.expr, &cfgs, out);
            collect_str_literals_from_stmts(&e.body.stmts, &cfgs, out);
        }
        Expr::Group(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::If(e) => {
            collect_str_literals_from_expr(&e.cond, &cfgs, out);
            collect_str_literals_from_stmts(&e.then_branch.stmts, &cfgs, out);
            if let Some((_, else_expr)) = &e.else_branch {
                collect_str_literals_from_expr(else_expr, &cfgs, out);
            }
        }
        Expr::Index(e) => {
            collect_str_literals_from_expr(&e.expr, &cfgs, out);
            collect_str_literals_from_expr(&e.index, &cfgs, out);
        }
        Expr::Let(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Lit(e) => {
            if let syn::Lit::Str(s) = &e.lit {
                out.entry(s.value()).or_default().push(join_cfgs(&cfgs));
            }
        }
        Expr::Loop(e) => collect_str_literals_from_stmts(&e.body.stmts, &cfgs, out),
        Expr::Macro(e) => {
            if !e.mac.path.is_ident("macro_rules") {
                collect_str_literals_from_macro_tokens(e.mac.tokens.clone(), &cfgs, out);
            }
        }
        Expr::Match(e) => {
            collect_str_literals_from_expr(&e.expr, &cfgs, out);
            for arm in &e.arms {
                if has_disabled_cfg(&arm.attrs) {
                    continue;
                }
                let arm_cfgs = extend_cfgs(&cfgs, &arm.attrs);
                if let Some((_, guard)) = &arm.guard {
                    collect_str_literals_from_expr(guard, &arm_cfgs, out);
                }
                collect_str_literals_from_expr(&arm.body, &arm_cfgs, out);
            }
        }
        Expr::MethodCall(e) => {
            collect_str_literals_from_expr(&e.receiver, &cfgs, out);
            for arg in &e.args {
                collect_str_literals_from_expr(arg, &cfgs, out);
            }
        }
        Expr::Paren(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Range(e) => {
            if let Some(start) = &e.start {
                collect_str_literals_from_expr(start, &cfgs, out);
            }
            if let Some(end) = &e.end {
                collect_str_literals_from_expr(end, &cfgs, out);
            }
        }
        Expr::RawAddr(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Reference(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Repeat(e) => {
            collect_str_literals_from_expr(&e.expr, &cfgs, out);
            collect_str_literals_from_expr(&e.len, &cfgs, out);
        }
        Expr::Return(e) => {
            if let Some(val) = &e.expr {
                collect_str_literals_from_expr(val, &cfgs, out);
            }
        }
        Expr::Struct(e) => {
            for field in &e.fields {
                if has_disabled_cfg(&field.attrs) {
                    continue;
                }
                let f_cfgs = extend_cfgs(&cfgs, &field.attrs);
                collect_str_literals_from_expr(&field.expr, &f_cfgs, out);
            }
            if let Some(rest) = &e.rest {
                collect_str_literals_from_expr(rest, &cfgs, out);
            }
        }
        Expr::Try(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::TryBlock(e) => collect_str_literals_from_stmts(&e.block.stmts, &cfgs, out),
        Expr::Tuple(e) => {
            for elem in &e.elems {
                collect_str_literals_from_expr(elem, &cfgs, out);
            }
        }
        Expr::Unary(e) => collect_str_literals_from_expr(&e.expr, &cfgs, out),
        Expr::Unsafe(e) => collect_str_literals_from_stmts(&e.block.stmts, &cfgs, out),
        Expr::Verbatim(ts) => {
            collect_str_literals_from_tokens(ts.clone(), &cfgs, out);
        }
        Expr::While(e) => {
            collect_str_literals_from_expr(&e.cond, &cfgs, out);
            collect_str_literals_from_stmts(&e.body.stmts, &cfgs, out);
        }
        Expr::Yield(e) => {
            if let Some(val) = &e.expr {
                collect_str_literals_from_expr(val, &cfgs, out);
            }
        }
        _ => {}
    }
}

fn collect_str_literals_from_macro_tokens(
    tokens: TokenStream,
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
) {
    if let Ok(expr) = syn::parse2::<Expr>(tokens.clone()) {
        collect_str_literals_from_expr(&expr, enclosing_cfgs, out);
        return;
    }
    let bracketed = TokenStream::from(TokenTree::Group(proc_macro2::Group::new(
        Delimiter::Bracket,
        tokens.clone(),
    )));
    if let Ok(Expr::Repeat(rep)) = syn::parse2::<Expr>(bracketed) {
        collect_str_literals_from_expr(&rep.expr, enclosing_cfgs, out);
        collect_str_literals_from_expr(&rep.len, enclosing_cfgs, out);
        return;
    }
    if let Ok(args) = syn::parse::Parser::parse2(
        syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
        tokens.clone(),
    ) {
        for expr in &args {
            collect_str_literals_from_expr(expr, enclosing_cfgs, out);
        }
        return;
    }
    collect_str_literals_from_tokens(tokens, enclosing_cfgs, out);
}

fn consume_disabled_prefix_len(trees: &[TokenTree]) -> Option<usize> {
    if trees.is_empty() {
        return None;
    }
    let total = trees.len();
    let stream: TokenStream = trees.iter().cloned().collect();
    let try_stmt = |input: syn::parse::ParseStream<'_>| -> syn::Result<usize> {
        let _stmt: syn::Stmt = input.parse()?;
        let rest: TokenStream = input.parse()?;
        Ok(total.saturating_sub(rest.into_iter().count()))
    };
    if let Ok(consumed) = syn::parse::Parser::parse2(try_stmt, stream.clone()) {
        if consumed > 0 {
            return Some(consumed);
        }
    }
    let try_arm = |input: syn::parse::ParseStream<'_>| -> syn::Result<usize> {
        let _arm: syn::Arm = input.parse()?;
        let rest: TokenStream = input.parse()?;
        Ok(total.saturating_sub(rest.into_iter().count()))
    };
    if let Ok(consumed) = syn::parse::Parser::parse2(try_arm, stream.clone()) {
        if consumed > 0 {
            return Some(consumed);
        }
    }
    let try_expr = |input: syn::parse::ParseStream<'_>| -> syn::Result<usize> {
        let _expr: Expr = input.parse()?;
        let rest: TokenStream = input.parse()?;
        Ok(total.saturating_sub(rest.into_iter().count()))
    };
    if let Ok(consumed) = syn::parse::Parser::parse2(try_expr, stream) {
        if consumed > 0 {
            return Some(consumed);
        }
    }
    None
}

fn skip_disabled_token_target(trees: &[TokenTree], mut i: usize) -> usize {
    if let Some(consumed) = consume_disabled_prefix_len(&trees[i..]) {
        return i + consumed;
    }
    while matches!(trees.get(i), Some(TokenTree::Punct(p)) if p.as_char() == '#')
        && matches!(trees.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket)
    {
        i += 2;
    }
    let is_ctrl = matches!(
        trees.get(i),
        Some(TokenTree::Ident(id))
            if matches!(id.to_string().as_str(), "if" | "while" | "for" | "match")
    );
    let mut ended_with_brace = false;
    while i < trees.len() {
        match &trees[i] {
            TokenTree::Punct(p) if p.as_char() == ';' => {
                i += 1;
                break;
            }
            TokenTree::Group(bg) if bg.delimiter() == Delimiter::Brace => {
                i += 1;
                ended_with_brace = true;
                break;
            }
            _ => i += 1,
        }
    }
    if is_ctrl
        && ended_with_brace
        && matches!(trees.get(i), Some(TokenTree::Group(bg)) if bg.delimiter() == Delimiter::Brace)
    {
        i += 1;
    }
    while ended_with_brace && matches!(trees.get(i), Some(TokenTree::Ident(id)) if id == "else") {
        i += 1;
        let else_if = matches!(trees.get(i), Some(TokenTree::Ident(id)) if id == "if");
        ended_with_brace = false;
        while i < trees.len() {
            match &trees[i] {
                TokenTree::Punct(p) if p.as_char() == ';' => {
                    i += 1;
                    break;
                }
                TokenTree::Group(bg) if bg.delimiter() == Delimiter::Brace => {
                    i += 1;
                    ended_with_brace = true;
                    break;
                }
                _ => i += 1,
            }
        }
        if else_if
            && ended_with_brace
            && matches!(trees.get(i), Some(TokenTree::Group(bg)) if bg.delimiter() == Delimiter::Brace)
        {
            i += 1;
        }
    }
    i
}

fn collect_str_literals_from_tokens(
    tokens: TokenStream,
    enclosing_cfgs: &[String],
    out: &mut BTreeMap<String, Vec<String>>,
) {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let mut i = 0;
    while i < trees.len() {
        // Skip local `macro_rules! name { ... }` templates at EVERY nesting depth so
        // macro-definition bodies never satisfy `literal:` selectors.
        if matches!(&trees[i], TokenTree::Ident(id) if id == "macro_rules")
            && matches!(trees.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!')
        {
            i += 2;
            if matches!(trees.get(i), Some(TokenTree::Ident(_))) {
                i += 1;
            }
            if matches!(trees.get(i), Some(TokenTree::Group(_))) {
                i += 1;
            }
            if matches!(trees.get(i), Some(TokenTree::Punct(p)) if p.as_char() == ';') {
                i += 1;
            }
            continue;
        }
        // Skip outer/inner attributes (`#[...]` / `#![...]`), including `#[doc = "..."]`
        // and `#[cfg(feature = "...")]`, so attribute strings never satisfy `literal:`.
        // When an outer attribute is a definitely-disabled `#[cfg(any())]` / `#[cfg(false)]`,
        // skip the immediately following statement/item/block (and any attached `else` chain).
        if matches!(&trees[i], TokenTree::Punct(p) if p.as_char() == '#') {
            if matches!(trees.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!')
                && matches!(trees.get(i + 2), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket)
            {
                i += 3;
                continue;
            }
            if let Some(TokenTree::Group(g)) = trees.get(i + 1) {
                if g.delimiter() == Delimiter::Bracket {
                    let disabled = token_group_is_disabled_cfg(g);
                    i += 2;
                    if disabled {
                        i = skip_disabled_token_target(&trees, i);
                    }
                    continue;
                }
            }
        }
        match &trees[i] {
            TokenTree::Group(group) => {
                if group.delimiter() == Delimiter::Brace {
                    if let Ok(block) = syn::parse2::<syn::Block>(TokenStream::from(
                        TokenTree::Group(group.clone()),
                    )) {
                        collect_str_literals_from_stmts(&block.stmts, enclosing_cfgs, out);
                        i += 1;
                        continue;
                    }
                }
                collect_str_literals_from_tokens(group.stream(), enclosing_cfgs, out);
            }
            TokenTree::Literal(lit) => {
                if let Ok(parsed) = syn::parse_str::<syn::LitStr>(&lit.to_string()) {
                    out.entry(parsed.value())
                        .or_default()
                        .push(join_cfgs(enclosing_cfgs));
                }
            }
            _ => {}
        }
        i += 1;
    }
}

fn validate(
    root: &Path,
    catalog: &Json,
    contract_owners: &[String],
    case_owners: &[String],
    discovered: &[Discovered],
    report: &mut Report,
) {
    let errors = &mut report.errors;
    if catalog.get("schema").and_then(Json::as_str) != Some(SCHEMA) {
        errors.push(format!("schema must be {SCHEMA:?}"));
    }
    for key in ["contracts", "targets", "cases"] {
        if catalog.get(key).and_then(Json::as_array).is_none() {
            errors.push(format!("{key} must be an array"));
        }
    }
    for (key, _) in catalog.as_object().unwrap_or_default() {
        if !["schema", "contracts", "targets", "cases"].contains(&key.as_str()) {
            errors.push(format!("unknown top-level field {key:?}"));
        }
    }

    // Contracts identify obligations; resolving their API semantics is out of scope.
    let mut contract_ids = BTreeSet::new();
    let mut contract_owner_by_id: BTreeMap<String, String> = BTreeMap::new();
    for (index, contract) in catalog
        .get("contracts")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let owner = contract_owners
            .get(index)
            .map_or(CATALOG_PATH, String::as_str);
        let Some(id) = contract.get("id").and_then(Json::as_str) else {
            errors.push("contract without string id".to_string());
            continue;
        };
        if !id.starts_with("C-")
            || id.len() <= 2
            || !id[2..]
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
        {
            errors.push(format!("contract id {id:?} must match C-[A-Z0-9-]+"));
        }
        if contract_ids.insert(id.to_string()) {
            contract_owner_by_id.insert(id.to_string(), owner.to_string());
        } else {
            let first_owner = contract_owner_by_id
                .get(id)
                .map_or(CATALOG_PATH, String::as_str);
            errors.push(format!(
                "duplicate contract id {id:?} (in {first_owner} and {owner})"
            ));
        }
        for field in ["title", "source"] {
            if contract
                .get(field)
                .and_then(Json::as_str)
                .is_none_or(str::is_empty)
            {
                errors.push(format!("contract {id}: missing field {field:?}"));
            }
        }
        if let Some(source) = contract.get("source").and_then(Json::as_str) {
            for part in source.split(';') {
                let path = part.split_whitespace().next().unwrap_or("");
                if !safe_relative(path) || !root.join(path).is_file() {
                    errors.push(format!(
                        "contract {id}: source path {path:?} does not exist"
                    ));
                }
            }
        }
        if !contract
            .get("obligations")
            .and_then(Json::as_array)
            .is_some_and(|a| {
                a.iter()
                    .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
            })
        {
            errors.push(format!(
                "contract {id}: obligations must be an array of non-empty strings"
            ));
        }
        for obligation in contract
            .get("obligations")
            .and_then(Json::as_array)
            .unwrap_or_default()
        {
            let Some(symbol) = obligation.as_str() else {
                errors.push(format!("contract {id}: obligation must be a string"));
                continue;
            };
            let _ = symbol; // A name alone does not resolve a public API.
        }
    }
    report.contracts = contract_ids.len();

    // Targets: every discovered target registered once, every entry real.
    let discovered_targets: BTreeSet<&str> = discovered.iter().map(|d| d.target.as_str()).collect();
    let mut registered_targets: BTreeMap<String, String> = BTreeMap::new();
    for target in catalog
        .get("targets")
        .and_then(Json::as_array)
        .unwrap_or_default()
    {
        let Some(path) = target.get("path").and_then(Json::as_str) else {
            errors.push("target without string path".to_string());
            continue;
        };
        let kind = target.get("kind").and_then(Json::as_str).unwrap_or("");
        if !["test", "bench", "lib", "example", "bin"].contains(&kind) {
            errors.push(format!("target {path}: invalid kind"));
        }
        let actual = discovered.iter().find(|d| d.target == path);
        if actual.is_some_and(|d| d.kind != kind) {
            errors.push(format!("target {path}: kind differs from Cargo metadata"));
        }
        if !target
            .get("features")
            .and_then(Json::as_array)
            .is_some_and(|f| {
                f.iter().all(|v| {
                    v.as_str().is_some_and(|s| {
                        !s.is_empty()
                            && actual.is_some_and(|d| d.available_features.iter().any(|x| x == s))
                    })
                })
            })
        {
            errors.push(format!(
                "target {path}: features must be known package feature strings"
            ));
        }
        if let (Some(d), Some(features)) = (actual, target.get("features").and_then(Json::as_array))
        {
            if d.features
                .iter()
                .any(|required| !features.iter().any(|v| v.as_str() == Some(required)))
            {
                errors.push(format!("target {path}: missing Cargo required-features"));
            }
        }
        if !safe_relative(path) || !root.join(path).is_file() {
            errors.push(format!("target {path}: file does not exist"));
        } else if !discovered_targets.contains(path) {
            errors.push(format!("target {path}: not a discovered Cargo target"));
        }
        if registered_targets
            .insert(path.to_string(), kind.to_string())
            .is_some()
        {
            errors.push(format!("duplicate target {path}"));
        }
    }
    for target in &discovered_targets {
        if !registered_targets.contains_key(*target) {
            errors.push(format!("uncovered target {target}: register it in targets"));
        }
    }

    // Cases.
    let mut ids = BTreeSet::new();
    let mut case_owner_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut covered: BTreeSet<(String, String)> = BTreeSet::new();
    let mut curated_contracts: BTreeSet<String> = BTreeSet::new();
    let mut file_cache: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut parsed_cache: BTreeMap<String, Option<ParsedSource>> = BTreeMap::new();
    for (index, case) in catalog
        .get("cases")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let case_owner = case_owners.get(index).map_or(CATALOG_PATH, String::as_str);
        report.cases += 1;
        let id = case
            .get("id")
            .and_then(Json::as_str)
            .unwrap_or("<missing id>")
            .to_string();
        for (key, _) in case.as_object().unwrap_or_default() {
            if !CASE_FIELDS.contains(&key.as_str()) && !CASE_OPTIONAL_FIELDS.contains(&key.as_str())
            {
                errors.push(format!("case {id}: unknown field {key:?}"));
            }
        }
        for field in CASE_FIELDS {
            if case.get(field).is_none() {
                errors.push(format!("case {id}: missing field {field:?}"));
            }
        }
        if !valid_case_id(&id) {
            errors.push(format!(
                "case id {id:?} must match [A-Z]+-[A-Z0-9_]+-[0-9]+"
            ));
        }
        if ids.insert(id.clone()) {
            case_owner_by_id.insert(id.clone(), case_owner.to_string());
        } else {
            let first_owner = case_owner_by_id
                .get(&id)
                .map_or(CATALOG_PATH, String::as_str);
            errors.push(format!(
                "duplicate case id {id:?} (in {first_owner} and {case_owner})"
            ));
        }
        if let Some(contract_owner) = contract_owner_by_id.get(&id) {
            errors.push(format!(
                "duplicate id {id:?}: collides between contract in {contract_owner} and case in {case_owner}"
            ));
        }
        let status = case.get("status").and_then(Json::as_str).unwrap_or("");
        if !STATUSES.contains(&status) {
            errors.push(format!("case {id}: status must be one of {STATUSES:?}"));
        }
        match status {
            "curated" => report.curated += 1,
            "unreviewed" => {
                report.scaffolded += 1;
                report
                    .unreviewed_cases
                    .push((id.clone(), case_owner.to_string()));
            }
            _ => {}
        }
        let kind = case.get("kind").and_then(Json::as_str).unwrap_or("");
        match case.get("tags").and_then(Json::as_array) {
            Some(tags) if !tags.is_empty() => {
                for tag in tags {
                    if !tag.as_str().is_some_and(|t| TAGS.contains(&t)) {
                        errors.push(format!(
                            "case {id}: tag {:?} not in the controlled vocabulary",
                            tag.as_str().unwrap_or("<non-string>")
                        ));
                    }
                }
            }
            _ => errors.push(format!("case {id}: tags must be a non-empty array")),
        }
        let declared_target = case.get("target").and_then(Json::as_str).unwrap_or("");
        let actual_target = discovered.iter().find(|d| d.target == declared_target);
        match case.get("features") {
            Some(Json::Str(inherit)) if inherit == "inherit" => {}
            Some(Json::Array(features))
                if features.iter().all(|f| {
                    f.as_str().is_some_and(|s| {
                        !s.is_empty()
                            && actual_target
                                .is_some_and(|d| d.available_features.iter().any(|x| x == s))
                    })
                }) => {}
            _ => errors.push(format!(
                "case {id}: features must be an array of strings or \"inherit\""
            )),
        }
        if !case
            .get("area")
            .and_then(Json::as_str)
            .is_some_and(|a| AREAS.contains(&a))
        {
            errors.push(format!("case {id}: area must be one of {AREAS:?}"));
        }
        if case
            .get("provenance")
            .and_then(Json::as_str)
            .is_none_or(str::is_empty)
        {
            errors.push(format!("case {id}: provenance must be a non-empty string"));
        }
        if let Some(provenance) = case.get("provenance").and_then(Json::as_str) {
            if provenance.starts_with("discovery:") {
                if provenance != "discovery:scaffold" {
                    errors.push(format!("case {id}: unknown discovery provenance"));
                }
            } else if !provenance.starts_with("review ") {
                let path = provenance.split_whitespace().next().unwrap_or("");
                if !safe_relative(path) || !root.join(path).is_file() {
                    errors.push(format!(
                        "case {id}: provenance path {path:?} does not exist"
                    ));
                }
            }
        }
        if kind == "benchmark" {
            if !case
                .get("timing")
                .and_then(Json::as_str)
                .is_some_and(|t| TIMINGS.contains(&t))
            {
                errors.push(format!(
                    "case {id}: benchmark timing must be one of {TIMINGS:?}"
                ));
            }
            if case
                .get("control")
                .and_then(Json::as_str)
                .is_none_or(str::is_empty)
            {
                errors.push(format!(
                    "case {id}: benchmark control must name the native control or \"none\""
                ));
            }
        }
        if !KINDS.contains(&kind) {
            errors.push(format!("case {id}: kind must be one of {KINDS:?}"));
        }
        let seed = case.get("seed").and_then(Json::as_str).unwrap_or("");
        if !SEEDS.contains(&seed) {
            errors.push(format!("case {id}: seed must be one of {SEEDS:?}"));
        }
        if !case
            .get("cost")
            .and_then(Json::as_str)
            .is_some_and(|c| COSTS.contains(&c))
        {
            errors.push(format!("case {id}: cost must be one of {COSTS:?}"));
        }
        let scenario = case.get("scenario").and_then(Json::as_str).unwrap_or("");
        let oracle = case.get("oracle").and_then(Json::as_str).unwrap_or("");
        if case
            .get("scenario")
            .and_then(Json::as_str)
            .is_none_or(|s| s.trim().is_empty())
            || case
                .get("oracle")
                .and_then(Json::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            errors.push(format!(
                "case {id}: scenario and oracle must be non-empty strings"
            ));
        }
        if !case
            .get("contracts")
            .and_then(Json::as_array)
            .is_some_and(|a| a.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())))
        {
            errors.push(format!("case {id}: contracts must be an array of strings"));
        }
        let contracts: Vec<&str> = case
            .get("contracts")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(Json::as_str)
            .collect();
        for contract in &contracts {
            if !contract_ids.contains(*contract) {
                errors.push(format!("case {id}: unknown contract {contract:?}"));
            }
        }
        if status == "curated" {
            if contracts.is_empty() {
                errors.push(format!("case {id}: curated case must reference a contract"));
            }
            if oracle.is_empty() || oracle == "unreviewed" {
                errors.push(format!("case {id}: curated case must name its oracle"));
            }
            if scenario.len() < 10 {
                errors.push(format!("case {id}: curated case needs a scenario"));
            }
            if kind == "unreviewed" || seed == "unreviewed" {
                errors.push(format!("case {id}: curated case cannot be unreviewed"));
            }
            for contract in &contracts {
                curated_contracts.insert((*contract).to_string());
            }
        }

        let file = case
            .get("file")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let selector = case
            .get("selector")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if !registered_targets.contains_key(declared_target) {
            errors.push(format!("case {id}: target must name a registered target"));
        }
        if (selector.starts_with("fn:") || selector.starts_with("literal:"))
            && declared_target != file
        {
            errors.push(format!(
                "case {id}: source selector must name its target file"
            ));
        }
        if (selector.starts_with("test:")
            || selector.starts_with("macro:")
            || selector.starts_with("fuzz:")
            || selector == "target"
            || selector == "bench")
            && !discovered
                .iter()
                .any(|d| d.target == declared_target && d.file == file && d.selector == selector)
        {
            errors.push(format!(
                "case {id}: selector does not belong to declared target"
            ));
        }
        let actual = discovered
            .iter()
            .find(|d| d.target == declared_target && d.file == file && d.selector == selector)
            .or_else(|| {
                discovered.iter().find(|d| {
                    d.target == declared_target && d.file == file && d.selector == "bench"
                })
            });
        if let Some(d) = actual {
            let expected = if d.cfg.is_empty() { "none" } else { &d.cfg };
            if case.get("cfg").and_then(Json::as_str) != Some(expected) {
                errors.push(format!(
                    "case {id}: cfg must match discovered conditions: {expected}"
                ));
            }
        } else if case
            .get("cfg")
            .and_then(Json::as_str)
            .is_none_or(str::is_empty)
        {
            errors.push(format!("case {id}: cfg must be a non-empty string"));
        }
        if !safe_relative(&file) {
            errors.push(format!(
                "case {id}: file must be a relative path inside the repository"
            ));
            continue;
        }
        let text = file_cache
            .entry(file.clone())
            .or_insert_with(|| fs::read_to_string(root.join(&file)).ok())
            .clone();
        let Some(text) = text else {
            errors.push(format!("case {id}: file {file:?} does not exist"));
            continue;
        };
        let target = discovered
            .iter()
            .find(|d| d.file == file && d.selector == selector)
            .map(|d| d.target.as_str())
            .or_else(|| {
                registered_targets
                    .get_key_value(&file)
                    .map(|(k, _)| k.as_str())
            });
        if target.is_none_or(|t| !registered_targets.contains_key(t)) {
            errors.push(format!(
                "case {id}: file {file:?} belongs to no registered target"
            ));
        }
        if !covered.insert((file.clone(), selector.clone())) {
            errors.push(format!(
                "case {id}: duplicate selector {selector:?} in {file}"
            ));
        }
        let case_cfg = case.get("cfg").and_then(Json::as_str).unwrap_or("");
        match selector.split_once(':') {
            Some(("test", name)) => {
                let ok = discovered
                    .iter()
                    .any(|d| d.file == file && d.selector == selector)
                    && !name.is_empty();
                if !ok {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                }
            }
            Some(("fn", name)) => {
                let parsed = parsed_cache
                    .entry(file.clone())
                    .or_insert_with(|| ParsedSource::parse(&text));
                if name.is_empty() {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                } else if let Some(p) = parsed.as_ref() {
                    if !name.contains("::") && p.fn_bare_counts.get(name).copied().unwrap_or(0) > 1
                    {
                        errors.push(format!(
                            "case {id}: selector {selector:?} in {file} is ambiguous (use a module-qualified name) (catalog {case_owner})"
                        ));
                    } else if let Some(cfgs) = p.fn_cfgs.get(name) {
                        if case_cfg == "none" && !cfgs.iter().any(String::is_empty) {
                            errors.push(format!(
                                "case {id}: selector {selector:?} in {file} is cfg-gated ({}) and cannot use cfg \"none\" (catalog {case_owner})",
                                cfgs.join(" | ")
                            ));
                        }
                    } else {
                        errors.push(format!(
                            "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                        ));
                    }
                } else {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                }
            }
            Some(("literal", literal)) => {
                let parsed = parsed_cache
                    .entry(file.clone())
                    .or_insert_with(|| ParsedSource::parse(&text));
                if literal.is_empty() {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                } else if let Some(p) = parsed.as_ref() {
                    if let Some(cfgs) = p.str_literals.get(literal) {
                        if case_cfg == "none" && !cfgs.iter().any(String::is_empty) {
                            errors.push(format!(
                                "case {id}: selector {selector:?} in {file} is cfg-gated ({}) and cannot use cfg \"none\" (catalog {case_owner})",
                                cfgs.join(" | ")
                            ));
                        }
                    } else {
                        errors.push(format!(
                            "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                        ));
                    }
                } else {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                }
            }
            Some(("fuzz" | "macro", _)) => {
                if !discovered
                    .iter()
                    .any(|d| d.file == file && d.selector == selector)
                {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                }
            }
            _ if selector == "bench" || selector == "target" => {
                if !discovered
                    .iter()
                    .any(|d| d.file == file && d.selector == selector)
                {
                    errors.push(format!(
                        "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                    ));
                }
            }
            _ => {
                errors.push(format!(
                    "case {id}: selector {selector:?} not found in {file} (catalog {case_owner})"
                ));
            }
        }
    }

    for item in discovered {
        if !covered.contains(&(item.file.clone(), item.selector.clone())) {
            errors.push(format!(
                "uncovered case: {} {} (run `scaffold` to add a stub)",
                item.file, item.selector
            ));
        }
    }
    report.contracts_without_curated_cases = contract_ids
        .iter()
        .filter(|id| !curated_contracts.contains(*id))
        .cloned()
        .collect();
}

fn valid_case_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    parts.len() == 3
        && !parts[0].is_empty()
        && parts[0].chars().all(|c| c.is_ascii_uppercase())
        && !parts[1].is_empty()
        && parts[1]
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !parts[2].is_empty()
        && parts[2].chars().all(|c| c.is_ascii_digit())
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

// ----------------------------------------------------------------- scaffold

/// Add `scaffolded` stubs for every uncovered target and case to the catalog
/// (creating it if absent). Existing entries are preserved verbatim.
fn scaffold(root: &Path) -> Result<usize, String> {
    let workspace = load_workspace(root, true)?;
    let discovered = discover(root, &workspace.isolated)?;
    // IDs share one namespace across catalog files (cases and contracts).
    let mut counters: BTreeMap<String, usize> = BTreeMap::new();
    for entry in workspace
        .catalog
        .get("cases")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .chain(
            workspace
                .catalog
                .get("contracts")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter(),
        )
    {
        if let Some(id) = entry.get("id").and_then(Json::as_str) {
            if let Some((prefix, number)) = id.rsplit_once('-') {
                let n = number.parse().unwrap_or(0);
                let entry = counters.entry(prefix.to_string()).or_insert(0);
                *entry = (*entry).max(n);
            }
        }
    }
    let mut added = 0;
    for base in &workspace.bases {
        let mut local = Vec::new();
        for item in &discovered {
            if owner(&workspace.bases, &item.target) != base {
                continue;
            }
            if owner(&workspace.bases, &item.file) != base && !base.is_empty() {
                return Err(format!(
                    "{}: selector file {} lies outside the catalog base {base}",
                    item.target, item.file
                ));
            }
            let mut item = item.clone();
            item.target = strip_base(base, &item.target);
            item.file = strip_base(base, &item.file);
            local.push(item);
        }
        let path = root.join(join_base(base, CATALOG_PATH));
        if local.is_empty() && !path.exists() {
            continue;
        }
        added += scaffold_file(&path, &local, &mut counters)?;
    }
    Ok(added)
}

/// Scaffolds one catalog file. `discovered` holds the items its base owns,
/// with paths relative to that base.
fn scaffold_file(
    path: &Path,
    discovered: &[Discovered],
    counters: &mut BTreeMap<String, usize>,
) -> Result<usize, String> {
    let mut catalog = match fs::read_to_string(path) {
        Ok(text) => Json::parse(&text)?,
        Err(_) => Json::Object(vec![
            ("schema".to_string(), Json::Str(SCHEMA.to_string())),
            ("contracts".to_string(), Json::Array(Vec::new())),
            ("targets".to_string(), Json::Array(Vec::new())),
            ("cases".to_string(), Json::Array(Vec::new())),
        ]),
    };
    let Json::Object(fields) = &mut catalog else {
        return Err("catalog root must be an object".to_string());
    };
    // Preserve IDs when an old unqualified selector has one unambiguous
    // structural match in the same file. Ambiguities remain errors for review.
    if let Some((_, Json::Array(cases))) = fields.iter_mut().find(|(k, _)| k == "cases") {
        for case in cases {
            let Some(file) = case.get("file").and_then(Json::as_str).map(str::to_string) else {
                continue;
            };
            let Some(selector) = case
                .get("selector")
                .and_then(Json::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            if let Some(name) = selector.strip_prefix("test:") {
                if !name.contains("::") {
                    let matches: Vec<_> = discovered
                        .iter()
                        .filter(|d| {
                            d.file == file
                                && (d.selector.starts_with("test:")
                                    || d.selector.starts_with("macro:"))
                                && d.selector.rsplit("::").next() == Some(name)
                        })
                        .collect();
                    if let Some(d) = matches.first().filter(|_| {
                        matches.len() == 1
                            || case.get("status").and_then(Json::as_str) == Some("unreviewed")
                    }) {
                        if let Json::Object(case_fields) = case {
                            if let Some((_, value)) =
                                case_fields.iter_mut().find(|(k, _)| k == "selector")
                            {
                                *value = Json::Str(d.selector.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    let mut added = 0;
    let existing_targets: BTreeSet<String> = field_array(fields, "targets")
        .iter()
        .filter_map(|t| t.get("path").and_then(Json::as_str).map(str::to_string))
        .collect();
    let mut covered: BTreeSet<(String, String)> = field_array(fields, "cases")
        .iter()
        .filter_map(|c| {
            Some((
                c.get("file")?.as_str()?.to_string(),
                c.get("selector")?.as_str()?.to_string(),
            ))
        })
        .collect();
    let mut new_targets = Vec::new();
    let mut new_cases = Vec::new();
    for item in discovered {
        if !existing_targets.contains(&item.target)
            && !new_targets
                .iter()
                .any(|t: &Json| t.get("path").and_then(Json::as_str) == Some(item.target.as_str()))
        {
            new_targets.push(Json::Object(vec![
                ("path".to_string(), Json::Str(item.target.clone())),
                ("kind".to_string(), Json::Str(item.kind.clone())),
                (
                    "features".to_string(),
                    Json::Array(item.features.iter().map(|f| Json::Str(f.clone())).collect()),
                ),
            ]));
            added += 1;
        }
        if covered.insert((item.file.clone(), item.selector.clone())) {
            let stem = Path::new(&item.target)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("UNKNOWN")
                .to_ascii_uppercase();
            let prefix = format!(
                "{}-{stem}",
                if item.selector == "bench" { "B" } else { "T" }
            );
            let counter = counters.entry(prefix.clone()).or_insert(0);
            *counter += 1;
            let selector_text = item.selector.trim_start_matches("test:").replace('_', " ");
            new_cases.push(Json::Object(vec![
                (
                    "id".to_string(),
                    Json::Str(format!("{prefix}-{counter:03}")),
                ),
                ("file".to_string(), Json::Str(item.file.clone())),
                ("selector".to_string(), Json::Str(item.selector.clone())),
                ("status".to_string(), Json::Str("unreviewed".to_string())),
                (
                    "tags".to_string(),
                    Json::Array(vec![
                        Json::Str("unreviewed".to_string()),
                        Json::Str(
                            if item.selector == "bench" {
                                "benchmark"
                            } else {
                                "integration"
                            }
                            .to_string(),
                        ),
                    ]),
                ),
                ("features".to_string(), Json::Str("inherit".to_string())),
                (
                    "area".to_string(),
                    Json::Str(area_of(&item.file).to_string()),
                ),
                (
                    "provenance".to_string(),
                    Json::Str("discovery:scaffold".to_string()),
                ),
                ("kind".to_string(), Json::Str("unreviewed".to_string())),
                ("contracts".to_string(), Json::Array(Vec::new())),
                ("oracle".to_string(), Json::Str("unreviewed".to_string())),
                (
                    "scenario".to_string(),
                    Json::Str(format!("scaffold: {selector_text}")),
                ),
                ("seed".to_string(), Json::Str("unreviewed".to_string())),
            ]));
            added += 1;
        }
    }
    push_all(fields, "targets", new_targets);
    push_all(fields, "cases", new_cases);
    if let Some((_, Json::Array(cases))) = fields.iter_mut().find(|(k, _)| k == "cases") {
        for case in cases {
            let Some(file) = case.get("file").and_then(Json::as_str).map(str::to_string) else {
                continue;
            };
            let Some(selector) = case
                .get("selector")
                .and_then(Json::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            let found = discovered
                .iter()
                .find(|d| d.file == file && d.selector == selector)
                .or_else(|| {
                    discovered
                        .iter()
                        .find(|d| d.target == file && d.selector == "bench")
                });
            let Some(found) = found else {
                continue;
            };
            if let Json::Object(fields) = case {
                if !fields.iter().any(|(k, _)| k == "target") {
                    fields.push(("target".into(), Json::Str(found.target.clone())));
                }
                if !fields.iter().any(|(k, _)| k == "cfg") {
                    fields.push((
                        "cfg".into(),
                        Json::Str(if found.cfg.is_empty() {
                            "none".into()
                        } else {
                            found.cfg.clone()
                        }),
                    ));
                }
                if !fields.iter().any(|(k, _)| k == "cost") {
                    fields.push(("cost".into(), Json::Str("unreviewed".into())));
                }
            }
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, catalog.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(added)
}

/// Owner area guessed from the file stem for scaffolded entries; curation
/// corrects it. The vocabulary is `AREAS`.
fn area_of(file: &str) -> &'static str {
    let stem = file.to_ascii_lowercase();
    if stem.contains("integer") {
        "integer"
    } else if stem.contains("domain") {
        "domain"
    } else if stem.contains("interval") || stem.contains("temporal") {
        "interval"
    } else if stem.contains("buf") {
        "buf"
    } else if stem.contains("concurrent")
        || stem.contains("snapshot")
        || stem.contains("publication")
    {
        "concurrent"
    } else if stem.contains("adaptive") || stem.contains("inline") {
        "adaptive"
    } else if stem.contains("adapter") || stem.contains("ecosystem") || stem.contains("rayon") {
        "adapters"
    } else if stem.contains("bitmap")
        || stem.contains("backend")
        || stem.contains("advanced")
        || stem.contains("specialized")
    {
        "backends"
    } else if stem.contains("metadata") || stem.contains("catalog") {
        "support"
    } else {
        "family"
    }
}

fn field_array<'a>(fields: &'a [(String, Json)], key: &str) -> &'a [Json] {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.as_array())
        .unwrap_or_default()
}

fn push_all(fields: &mut Vec<(String, Json)>, key: &str, items: Vec<Json>) {
    if let Some((_, Json::Array(existing))) = fields.iter_mut().find(|(k, _)| k == key) {
        existing.extend(items);
    } else {
        fields.push((key.to_string(), Json::Array(items)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("frost-catalog-{}-{n}", std::process::id()));
            fs::create_dir_all(root.join("tests/a")).unwrap();
            fs::create_dir_all(root.join("tests/support")).unwrap();
            fs::create_dir_all(root.join("benches")).unwrap();
            fs::create_dir_all(root.join("src")).unwrap();
            fs::create_dir_all(root.join("docs")).unwrap();
            fs::write(root.join("docs/x.md"), "fixture contract\n").unwrap();
            fs::create_dir_all(root.join("verification/metadata")).unwrap();
            fs::write(root.join("Cargo.toml"), "[package]\nname = \"catalog-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\nstd = []\n").unwrap();
            fs::write(
                root.join("Cargo.lock"),
                "version = 4\n[[package]]\nname = \"catalog-fixture\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
            fs::write(
                root.join("tests/a.rs"),
                "#[path = \"a/live.rs\"]\nmod live;\n#[test]\nfn first() {}\n\nproptest! {\n    #[test]\n    fn second(x in 0..3) {}\n}\n// #[test] in a comment is ignored\n",
            )
            .unwrap();
            fs::write(
                root.join("tests/a/live.rs"),
                "#[test]\n#[should_panic]\nfn third() {}\n",
            )
            .unwrap();
            fs::write(
                root.join("tests/support/mod.rs"),
                "#[test]\nfn not_a_target() {}\n",
            )
            .unwrap();
            fs::write(
                root.join("benches/b.rs"),
                "fn case(name: &str) {}\nfn main() { case(\"balanced\"); }\n",
            )
            .unwrap();
            fs::write(
                root.join("src/lib.rs"),
                "pub struct Thing;\nimpl Thing { pub fn probe(&self) {} }\n",
            )
            .unwrap();
            fs::write(
                root.join(bench::SIDECAR_PATH),
                "{\"schema\": \"frost-bench-inventory/1\", \"targets\": {\"benches/b.rs\": [\n  {\"name\": \"balanced.frost_count\", \"timing\": \"operation\", \"status\": \"unreviewed\", \"tags\": [\"benchmark\", \"unreviewed\"], \"features\": \"inherit\", \"scenario\": \"dataset balanced; operation frost_count\", \"control\": \"none\", \"area\": \"family\", \"provenance\": \"fixture\", \"seed\": \"unreviewed\", \"cost\": \"timed\", \"contracts\": []}\n]}}\n",
            )
            .unwrap();
            bench::sync_tags_sidecar(&root, "workspace").unwrap();
            Self { root }
        }

        fn write_catalog(&self, text: &str) {
            fs::write(self.root.join(CATALOG_PATH), text).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn valid_catalog() -> String {
        r#"{
  "schema": "frost-verification-catalog/1",
  "contracts": [
    {"id": "C-THING", "title": "Thing probes", "source": "docs/x.md", "obligations": ["Thing::probe", "Thing"]}
  ],
  "targets": [
    {"path": "tests/a.rs", "kind": "test", "features": ["std"]},
    {"path": "src/lib.rs", "kind": "lib", "features": []},
    {"path": "benches/b.rs", "kind": "bench", "features": []}
  ],
  "cases": [
    {"id": "T-A-001", "target": "tests/a.rs", "cfg": "none", "file": "tests/a.rs", "selector": "test:first", "status": "curated", "kind": "contract", "tags": ["integration"], "features": "inherit", "area": "family", "provenance": "docs/x.md", "contracts": ["C-THING"], "oracle": "hand-expected", "scenario": "first probes the thing", "seed": "none", "cost": "fast"},
    {"id": "T-A-002", "target": "tests/a.rs", "cfg": "none", "cost": "unreviewed", "file": "tests/a.rs", "selector": "test:second", "status": "unreviewed", "kind": "unreviewed", "tags": ["unreviewed"], "features": "inherit", "area": "family", "provenance": "discovery:scaffold", "contracts": [], "oracle": "unreviewed", "scenario": "scaffold", "seed": "unreviewed"},
    {"id": "T-A-003", "target": "tests/a.rs", "cfg": "none", "cost": "unreviewed", "file": "tests/a/live.rs", "selector": "test:live::third", "status": "curated", "kind": "regression", "tags": ["integration"], "features": ["std"], "area": "concurrent", "provenance": "docs/x.md", "contracts": ["C-THING"], "oracle": "hand-expected", "scenario": "module file case resolves", "seed": "none"},
    {"id": "T-LIB-001", "target": "src/lib.rs", "cfg": "none", "cost": "unreviewed", "file": "src/lib.rs", "selector": "target", "status": "unreviewed", "kind": "unreviewed", "tags": ["unreviewed"], "features": "inherit", "area": "family", "provenance": "discovery:scaffold", "contracts": [], "oracle": "unreviewed", "scenario": "target scaffold", "seed": "unreviewed"},
    {"id": "B-B-001", "target": "benches/b.rs", "cfg": "none", "file": "benches/b.rs", "selector": "bench", "status": "curated", "kind": "benchmark", "tags": ["benchmark"], "features": "inherit", "area": "family", "provenance": "docs/x.md", "contracts": ["C-THING"], "oracle": "BTreeSet before timing", "scenario": "benchmark target registered", "seed": "fixed", "cost": "timed", "timing": "operation", "control": "std_count"},
    {"id": "B-B-002", "target": "benches/b.rs", "cfg": "none", "file": "benches/b.rs", "selector": "literal:balanced", "status": "curated", "kind": "benchmark", "tags": ["benchmark", "native-control"], "features": "inherit", "area": "family", "provenance": "docs/x.md", "contracts": ["C-THING"], "oracle": "BTreeSet before timing", "scenario": "balanced case literal", "seed": "fixed", "cost": "timed", "timing": "operation", "control": "std_count"}
  ]
}
"#
        .to_string()
    }

    fn errors_for(fixture: &Fixture, catalog: &str) -> Vec<String> {
        fixture.write_catalog(catalog);
        check(&fixture.root).errors
    }

    fn run_cli_capture(args: &[&str]) -> (ExitCode, String, String) {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_cli(&owned, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).expect("utf8 stdout"),
            String::from_utf8(err).expect("utf8 stderr"),
        )
    }

    #[test]
    fn standalone_inventory_requires_tags_companion_except_isolated_pilot() {
        let fixture = Fixture::new();
        fixture.write_catalog(&valid_catalog());
        let listing = fixture.root.join("inventory.txt");
        fs::write(
            &listing,
            "case,iterations\ncase\tbalanced.frost_count\toperation\n",
        )
        .unwrap();

        // Removing companion `bench-tags.json` on a package root MUST fail standalone `inventory`.
        fs::remove_file(fixture.root.join(bench::TAGS_SIDECAR_PATH)).unwrap();
        let err = inventory(&fixture.root, "benches/b.rs", &listing).unwrap_err();
        assert!(
            err.contains("bench-tags.json"),
            "expected missing companion error, got: {err}"
        );

        // A package-root inventory with a `[package]` Cargo.toml, a copied nested
        // `verification/criterion-pilot/Cargo.toml`, and the exact pilot target name
        // MUST STILL fail standalone CLI `inventory` when `bench-tags.json` is absent.
        let spoof_root =
            std::env::temp_dir().join(format!("frost-catalog-spoof-pilot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&spoof_root);
        fs::create_dir_all(spoof_root.join("verification/metadata")).unwrap();
        fs::create_dir_all(spoof_root.join("verification/criterion-pilot")).unwrap();
        fs::write(
            spoof_root.join("Cargo.toml"),
            "[package]\nname = \"spoof-package\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(
            spoof_root.join("verification/criterion-pilot/Cargo.toml"),
            "[package]\nname = \"frost-criterion-pilot\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(
            spoof_root.join(bench::SIDECAR_PATH),
            "{\"schema\": \"frost-bench-inventory/1\", \"targets\": {\"verification/criterion-pilot/benches/ordered_set.rs\": [\n  {\"name\": \"ordered.balanced_65536.frost_count\", \"timing\": \"operation\", \"status\": \"curated\", \"tags\": [\"benchmark\"], \"features\": \"inherit\", \"scenario\": \"pilot\", \"control\": \"none\", \"area\": \"family\", \"provenance\": \"fixture\", \"seed\": \"none\", \"cost\": \"timed\", \"contracts\": []}\n]}}\n",
        )
        .unwrap();
        let spoof_list = spoof_root.join("pilot.list");
        fs::write(
            &spoof_list,
            "case\tordered.balanced_65536.frost_count\toperation\n",
        )
        .unwrap();
        let (spoof_code, _, spoof_err) = run_cli_capture(&[
            "inventory",
            "verification/criterion-pilot/benches/ordered_set.rs",
            spoof_list.to_str().unwrap(),
            "--root",
            spoof_root.to_str().unwrap(),
        ]);
        assert_ne!(spoof_code, ExitCode::SUCCESS);
        assert!(
            spoof_err.contains("bench-tags.json"),
            "package-root pilot-shaped fixture must require bench-tags.json, got: {spoof_err}"
        );
        // Removing root Cargo.toml altogether must also fail closed.
        fs::remove_file(spoof_root.join("Cargo.toml")).unwrap();
        let (no_manifest_code, _, no_manifest_err) = run_cli_capture(&[
            "inventory",
            "verification/criterion-pilot/benches/ordered_set.rs",
            spoof_list.to_str().unwrap(),
            "--root",
            spoof_root.to_str().unwrap(),
        ]);
        assert_ne!(no_manifest_code, ExitCode::SUCCESS);
        assert!(
            no_manifest_err.contains("bench-tags.json"),
            "non-workspace fixture without root Cargo.toml must require bench-tags.json, got: {no_manifest_err}"
        );
        let _ = fs::remove_dir_all(&spoof_root);

        // Only a Cargo workspace root (declaring `[workspace]` in root `Cargo.toml` and
        // owning `verification/criterion-pilot/Cargo.toml`) targeting the exact registered
        // pilot `ordered_set.rs` is exempt from `bench-tags.json`.
        let pilot_root =
            std::env::temp_dir().join(format!("frost-catalog-pilot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&pilot_root);
        fs::create_dir_all(pilot_root.join("verification/metadata")).unwrap();
        fs::create_dir_all(pilot_root.join("verification/criterion-pilot")).unwrap();
        fs::write(
            pilot_root.join("Cargo.toml"),
            "[workspace]\nmembers = []\n",
        )
        .unwrap();
        fs::write(
            pilot_root.join("verification/criterion-pilot/Cargo.toml"),
            "[package]\nname = \"frost-criterion-pilot\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(
            pilot_root.join(bench::SIDECAR_PATH),
            "{\"schema\": \"frost-bench-inventory/1\", \"targets\": {\"verification/criterion-pilot/benches/ordered_set.rs\": [\n  {\"name\": \"ordered.balanced_65536.frost_count\", \"timing\": \"operation\", \"status\": \"curated\", \"tags\": [\"benchmark\"], \"features\": \"inherit\", \"scenario\": \"pilot\", \"control\": \"none\", \"area\": \"family\", \"provenance\": \"fixture\", \"seed\": \"none\", \"cost\": \"timed\", \"contracts\": []}\n]}}\n",
        )
        .unwrap();
        let pilot_list = pilot_root.join("pilot.list");
        fs::write(
            &pilot_list,
            "case\tordered.balanced_65536.frost_count\toperation\n",
        )
        .unwrap();
        let (pilot_code, _, pilot_err) = run_cli_capture(&[
            "inventory",
            "verification/criterion-pilot/benches/ordered_set.rs",
            pilot_list.to_str().unwrap(),
            "--root",
            pilot_root.to_str().unwrap(),
        ]);
        assert_eq!(pilot_code, ExitCode::SUCCESS, "pilot stderr: {pilot_err}");
        let _ = fs::remove_dir_all(&pilot_root);
    }

    #[test]
    fn executed_benchmark_inventory_rejects_an_omitted_case() {
        let fixture = Fixture::new();
        fixture.write_catalog(&valid_catalog());
        let listing = fixture.root.join("inventory.txt");
        fs::write(
            &listing,
            "case,iterations\ncase\tbalanced.frost_count\toperation\n",
        )
        .unwrap();
        assert_eq!(
            inventory(&fixture.root, "benches/b.rs", &listing).unwrap(),
            Vec::<String>::new()
        );
        // A new operation under the already registered `balanced` dataset.
        fs::write(
            &listing,
            "case,iterations\ncase\tbalanced.frost_count\toperation\ncase\tbalanced.new_operation\toperation\n",
        )
        .unwrap();
        let errors = inventory(&fixture.root, "benches/b.rs", &listing).unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.contains("balanced.new_operation is not registered")),
            "{errors:?}"
        );
        // Empty and malformed listings are errors, not silent passes.
        fs::write(&listing, "case,iterations\n").unwrap();
        assert!(
            inventory(&fixture.root, "benches/b.rs", &listing)
                .unwrap_err()
                .contains("no case lines")
        );
        fs::write(&listing, "case\tbalanced.frost_count\tguess\n").unwrap();
        assert!(
            inventory(&fixture.root, "benches/b.rs", &listing)
                .unwrap_err()
                .contains("timing \"guess\"")
        );
        // The structural check also rejects a sidecar entry with bad metadata.
        fs::write(
            fixture.root.join(bench::SIDECAR_PATH),
            "{\"schema\": \"frost-bench-inventory/1\", \"targets\": {\"benches/b.rs\": [\n  {\"name\": \"balanced.frost_count\", \"timing\": \"operation\", \"status\": \"unreviewed\", \"tags\": [], \"features\": \"inherit\", \"scenario\": \"short\", \"control\": \"\", \"area\": \"family\", \"provenance\": \"fixture\", \"seed\": \"unreviewed\", \"cost\": \"timed\", \"contracts\": []}\n]}}\n",
        )
        .unwrap();
        let report = check(&fixture.root);
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("tags must be a non-empty array")),
            "{:?}",
            report.errors
        );
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("scenario must describe")),
            "{:?}",
            report.errors
        );
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("control must name")),
            "{:?}",
            report.errors
        );
    }

    #[test]
    fn discovery_finds_tests_in_targets_and_module_files_only() {
        let fixture = Fixture::new();
        let found = discover(&fixture.root, &[]).unwrap();
        let selectors: Vec<String> = found
            .iter()
            .map(|d| format!("{} {}", d.file, d.selector))
            .collect();
        assert_eq!(
            selectors,
            [
                "benches/b.rs bench",
                "src/lib.rs target",
                "tests/a.rs test:first",
                "tests/a.rs test:second",
                "tests/a/live.rs test:live::third"
            ]
        );
        assert!(found.iter().all(|d| d.target == "tests/a.rs"
            || d.target == "benches/b.rs"
            || d.target == "src/lib.rs"));
    }

    #[test]
    fn discovery_handles_directory_target_paths_names_and_non_code() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.root.join("tests/nested/odd")).unwrap();
        fs::write(
            fixture.root.join("tests/nested/main.rs"),
            r##"
            #[path = "odd/elsewhere.rs"] mod outside;
            mod left { #[test] fn same() {} }
            mod right { #[test] fn same() {} }
            proptest! { #[cfg(feature = "std")] #[test] fn property(x in 0..2) {} }
            prop_state_machine! { #[test] fn machine(sequential 1..4 => Machine); }
            #[kani::proof] fn proof() {}
            #[cfg(feature = "std")] macro_rules! has_one { () => { #[test] fn generated() {} }; }
            const TEXT: &str = r#"#[test] fn fake() {}"#;
            // #[test] fn comment_only() {}
        "##,
        )
        .unwrap();
        fs::write(
            fixture.root.join("tests/nested/odd/elsewhere.rs"),
            "#[path = \"sibling.rs\"] mod child;\n#[test] fn from_path() {}\n",
        )
        .unwrap();
        fs::write(
            fixture.root.join("tests/nested/odd/sibling.rs"),
            "#[test] fn sibling() {}\n",
        )
        .unwrap();
        let found = discover(&fixture.root, &[]).unwrap();
        let selectors: BTreeSet<_> = found
            .iter()
            .filter(|d| d.target == "tests/nested/main.rs")
            .map(|d| d.selector.as_str())
            .collect();
        assert_eq!(
            selectors,
            [
                "macro:has_one::generated",
                "test:left::same",
                "test:machine",
                "test:outside::child::sibling",
                "test:outside::from_path",
                "test:proof",
                "test:property",
                "test:right::same"
            ]
            .into_iter()
            .collect()
        );
        assert!(
            found
                .iter()
                .any(|d| d.file == "tests/nested/odd/elsewhere.rs")
        );
        assert!(found.iter().any(|d| d.selector == "test:property"
            && d.cfg.contains("feature")
            && d.cfg.contains("std")));
        assert!(
            found
                .iter()
                .any(|d| d.selector == "macro:has_one::generated" && d.cfg.contains("std"))
        );

        // Acceptance fixture for expression-position contract macros vs arbitrary
        // item macros: explicit wrappers calling local/imported expression macros
        // and cfg-gated nested wrappers are discovered cleanly; an arbitrary item
        // macro invocation does NOT produce a concrete `test:` selector, and
        // misleading string/comment decoys are ignored.
        fs::write(
            fixture.root.join("tests/nested/main.rs"),
            r##"
            macro_rules! local_expr_check { ($x:expr) => { assert_eq!($x, 1); }; }
            macro_rules! item_gen { ($name:ident) => { #[test] fn $name() {} }; }

            #[test]
            fn explicit_wrapper_uses_expr_macros() {
                local_expr_check!(1);
                imported::expr_check!(1);
            }

            #[cfg(feature = "std")]
            mod gated {
                #[test]
                fn nested_wrapper() {
                    local_expr_check!(1);
                }
            }

            item_gen!(hidden_generated_test);
            const DECOY: &str = "#[test] fn decoy_in_string() {}";
            // #[test] fn decoy_in_comment() {}
        "##,
        )
        .unwrap();
        let found_expr = discover(&fixture.root, &[]).unwrap();
        let nested_tuples: BTreeSet<(String, String, String, String)> = found_expr
            .iter()
            .filter(|d| d.target == "tests/nested/main.rs")
            .map(|d| {
                (
                    d.target.clone(),
                    d.file.clone(),
                    d.selector.clone(),
                    d.cfg.clone(),
                )
            })
            .collect();
        assert_eq!(
            nested_tuples,
            [
                (
                    "tests/nested/main.rs".to_string(),
                    "tests/nested/main.rs".to_string(),
                    "test:explicit_wrapper_uses_expr_macros".to_string(),
                    String::new(),
                ),
                (
                    "tests/nested/main.rs".to_string(),
                    "tests/nested/main.rs".to_string(),
                    "test:gated::nested_wrapper".to_string(),
                    "cfg (feature = \"std\")".to_string(),
                ),
            ]
            .into_iter()
            .collect()
        );
    }

    #[test]
    fn validation_rejects_wrong_collection_types_and_missing_cases() {
        let fixture = Fixture::new();
        let broken = valid_catalog().replace("\"contracts\": [\"C-THING\"]", "\"contracts\": [1]");
        let errors = errors_for(&fixture, &broken);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("contracts must be an array of strings")),
            "{errors:?}"
        );
        let broken = valid_catalog().replace("\"tags\": [\"integration\"]", "\"tags\": []");
        let errors = errors_for(&fixture, &broken);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("tags must be a non-empty array")),
            "{errors:?}"
        );
        let broken = valid_catalog().replace("test:second", "test:stale");
        let errors = errors_for(&fixture, &broken);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("selector \"test:stale\" not found")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("uncovered case") && e.contains("test:second")),
            "{errors:?}"
        );
        let broken = valid_catalog().replace("\"features\": [\"std\"]", "\"features\": [17]");
        let errors = errors_for(&fixture, &broken);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("features must be known package feature strings")),
            "{errors:?}"
        );
        let broken =
            valid_catalog().replace("\"cfg\": \"none\"", "\"cfg\": \"cfg (feature = xyz)\"");
        let errors = errors_for(&fixture, &broken);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("cfg must match discovered conditions")),
            "{errors:?}"
        );

        // Hole 1 CLI fixtures: missing or wrong-typed required top-level arrays
        // (`contracts`, `targets`, `cases`), wrong-typed optional `isolated`, and
        // invalid `isolated` member paths must exit 1 with source catalog path and
        // field name on stdout, empty stderr, and byte-identical files on disk.
        let root_str = fixture.root.to_str().unwrap();
        let root_catalog_path = fixture.root.join(CATALOG_PATH);
        let root_cases: [(&str, String); 8] = [
            (
                "contracts",
                r#"{"schema":"frost-verification-catalog/1","targets":[],"cases":[]}"#.to_string(),
            ),
            (
                "targets",
                r#"{"schema":"frost-verification-catalog/1","contracts":[],"cases":[]}"#.to_string(),
            ),
            (
                "cases",
                r#"{"schema":"frost-verification-catalog/1","contracts":[],"targets":[]}"#
                    .to_string(),
            ),
            (
                "contracts",
                r#"{"schema":"frost-verification-catalog/1","contracts":{},"targets":[],"cases":[]}"#
                    .to_string(),
            ),
            (
                "targets",
                r#"{"schema":"frost-verification-catalog/1","contracts":[],"targets":null,"cases":[]}"#
                    .to_string(),
            ),
            (
                "cases",
                r#"{"schema":"frost-verification-catalog/1","contracts":[],"targets":[],"cases":42}"#
                    .to_string(),
            ),
            (
                "isolated",
                r#"{"schema":"frost-verification-catalog/1","isolated":"other/Cargo.toml","contracts":[],"targets":[],"cases":[]}"#
                    .to_string(),
            ),
            (
                "isolated",
                r#"{"schema":"frost-verification-catalog/1","isolated":["../escape/Cargo.toml"],"contracts":[],"targets":[],"cases":[]}"#
                    .to_string(),
            ),
        ];
        for (field, content) in root_cases {
            fixture.write_catalog(&content);
            let before_bytes = fs::read(&root_catalog_path).unwrap();
            let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
            assert_eq!(code, ExitCode::from(1), "field {field}: {stdout}");
            assert!(stderr.is_empty(), "expected empty stderr, got: {stderr}");
            assert!(
                stdout.contains(CATALOG_PATH) && stdout.contains(field),
                "stdout must identify catalog file and field {field:?}: {stdout}"
            );
            assert_eq!(
                fs::read(&root_catalog_path).unwrap(),
                before_bytes,
                "check must not mutate catalog bytes"
            );
        }

        // Also enforce per-file top-level array shape on a contract-free member catalog.
        let ws = workspace_fixture();
        let ws_root_str = ws.root.to_str().unwrap();
        let member_path = ws.root.join("crates/member").join(CATALOG_PATH);
        let member_orig = fs::read_to_string(&member_path).unwrap();
        for (field, bad_member) in [
            ("contracts", member_orig.replace("\"contracts\": [],\n", "")),
            (
                "contracts",
                member_orig.replace("\"contracts\": []", "\"contracts\": {}"),
            ),
            (
                "isolated",
                member_orig.replace(
                    "\"contracts\": [],",
                    "\"isolated\": {\"path\": \"x/Cargo.toml\"},\n  \"contracts\": [],",
                ),
            ),
        ] {
            fs::write(&member_path, &bad_member).unwrap();
            let before_bytes = fs::read(&member_path).unwrap();
            let (code, stdout, stderr) = run_cli_capture(&["check", "--root", ws_root_str]);
            assert_eq!(code, ExitCode::from(1), "member field {field}: {stdout}");
            assert!(stderr.is_empty(), "expected empty stderr, got: {stderr}");
            assert!(
                stdout.contains("crates/member/verification/metadata/catalog.json")
                    && stdout.contains(field),
                "stdout must identify member catalog base and field {field:?}: {stdout}"
            );
            assert_eq!(fs::read(&member_path).unwrap(), before_bytes);
        }

        // Usage errors route to stderr and exit 2.
        let (code, stdout, stderr) = run_cli_capture(&["bogus-subcommand"]);
        assert_eq!(code, ExitCode::from(2));
        assert!(stdout.is_empty(), "usage stdout should be empty: {stdout}");
        assert!(stderr.contains("usage:"), "{stderr}");
    }

    #[test]
    fn valid_catalog_passes_and_reports_gaps_honestly() {
        let fixture = Fixture::new();
        fixture.write_catalog(&valid_catalog());
        let report = check(&fixture.root);
        assert_eq!(report.errors, Vec::<String>::new());
        assert_eq!((report.discovered_tests, report.discovered_benches), (3, 1));
        assert_eq!((report.cases, report.curated, report.scaffolded), (6, 4, 2));
        assert!(report.contracts_without_curated_cases.is_empty());

        // First-use CR-META-7 `interval`, `domain`, `buf`, `zero-alloc`, and
        // `adapters` vocabulary (tags and areas) are accepted.
        let interval_catalog = valid_catalog().replace(
            "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
            "\"tags\": [\"interval\", \"domain\", \"buf\", \"zero-alloc\", \"adapters\", \"integration\"], \"features\": \"inherit\", \"area\": \"interval\"",
        );
        let interval_report = errors_for(&fixture, &interval_catalog);
        assert_eq!(interval_report, Vec::<String>::new());
        for area in ["domain", "buf", "adapters"] {
            let area_catalog = valid_catalog().replace(
                "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
                &format!(
                    "\"tags\": [\"{area}\", \"zero-alloc\", \"integration\"], \"features\": \"inherit\", \"area\": \"{area}\""
                ),
            );
            assert_eq!(errors_for(&fixture, &area_catalog), Vec::<String>::new());
        }

        // First-use CR-META-7 `bag-algebra`, `allen` and `footprint` tags are
        // accepted; misspelled tags are still rejected.
        for (tag, accepted) in [
            ("bag-algebra", true),
            ("bag_algebra", false),
            ("allen", true),
            ("allen_algebra", false),
            ("footprint", true),
            ("footprint_bounds", false),
            ("footprints", false),
        ] {
            let tag_catalog = valid_catalog().replace(
                "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
                &format!(
                    "\"tags\": [\"{tag}\", \"zero-alloc\"], \"features\": \"inherit\", \"area\": \"family\""
                ),
            );
            let errors = errors_for(&fixture, &tag_catalog);
            assert_eq!(errors.is_empty(), accepted, "{tag}: {errors:?}");
        }

        // First-use CR-META-7 vocabulary for `T51` and `T61` (ADR-0020).
        assert_eq!((TAGS.len(), AREAS.len()), (42, 14));
        let e5_catalog = valid_catalog().replace(
            "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
            "\"tags\": [\"prefix\", \"mphf\", \"succinct\", \"lpm\", \"integration\"], \"features\": \"inherit\", \"area\": \"trie\"",
        );
        assert_eq!(errors_for(&fixture, &e5_catalog), Vec::<String>::new());
        // Check each term independently and reject spelling variants.
        for (tag, accepted) in [
            ("prefix", true),
            ("prefixes", false),
            ("prefix-trie", false),
            ("Prefix", false),
            ("mphf", true),
            ("mph", false),
            ("MPHF", false),
            ("frost-mphf", false),
            ("succinct", true),
            ("succint", false),
            ("elias-fano", false),
            ("rank-select", false),
            ("lpm", true),
            ("lpm-map", false),
            ("longest-prefix", false),
            ("cidr", false),
            ("filter", true),
            ("filters", false),
            ("frost-filter", false),
            ("static-func", true),
            ("static_func", false),
            ("static-funcs", false),
        ] {
            let tag_catalog = valid_catalog().replace(
                "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
                &format!(
                    "\"tags\": [\"{tag}\", \"integration\"], \"features\": \"inherit\", \"area\": \"family\""
                ),
            );
            let errors = errors_for(&fixture, &tag_catalog);
            assert_eq!(errors.is_empty(), accepted, "{tag}: {errors:?}");
            if !accepted {
                assert!(
                    errors.iter().any(|e| e.contains(&format!(
                        "T-A-001: tag \"{tag}\" not in the controlled vocabulary"
                    ))),
                    "{tag}: {errors:?}"
                );
            }
        }
        // Package areas and tag-only terms are checked independently.
        for (area, accepted) in [
            ("trie", true),
            ("tries", false),
            ("frost-trie", false),
            ("mphf", true),
            ("mph", false),
            ("frost-mphf", false),
            ("prefix", false),
            ("succinct", false),
            ("lpm", false),
            ("filter", true),
            ("filters", false),
            ("frost-filter", false),
            ("static-func", false),
        ] {
            let area_catalog = valid_catalog().replace(
                "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
                &format!(
                    "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"{area}\""
                ),
            );
            let errors = errors_for(&fixture, &area_catalog);
            assert_eq!(errors.is_empty(), accepted, "{area}: {errors:?}");
            if !accepted {
                assert!(
                    errors
                        .iter()
                        .any(|e| e.contains("T-A-001: area must be one of")),
                    "{area}: {errors:?}"
                );
            }
        }
    }

    #[test]
    fn duplicate_ids_and_selectors_are_rejected() {
        let fixture = Fixture::new();
        let dup_id = valid_catalog().replace("\"id\": \"T-A-002\"", "\"id\": \"T-A-001\"");
        let errors = errors_for(&fixture, &dup_id);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("duplicate case id \"T-A-001\"")),
            "{errors:?}"
        );
        let dup_selector = valid_catalog().replace(
            "\"selector\": \"test:second\"",
            "\"selector\": \"test:first\"",
        );
        let errors = errors_for(&fixture, &dup_selector);
        assert!(
            errors.iter().any(|e| e.contains("duplicate selector")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("uncovered case: tests/a.rs test:second")),
            "{errors:?}"
        );
        let dup_contract = valid_catalog().replace(
            "\"contracts\": [\n    {",
            "\"contracts\": [\n    {\"id\": \"C-THING\", \"title\": \"t\", \"source\": \"s\", \"obligations\": []},\n    {",
        );
        let errors = errors_for(&fixture, &dup_contract);
        assert!(
            errors.iter().any(|e| e.contains("duplicate contract id")),
            "{errors:?}"
        );

        // Hole 2: cross-kind collision (`C-API-001` is legal under both contract
        // and case grammars) inside a single catalog must be rejected.
        let cross_kind = valid_catalog()
            .replace("\"id\": \"C-THING\"", "\"id\": \"C-API-001\"")
            .replace(
                "\"contracts\": [\"C-THING\"]",
                "\"contracts\": [\"C-API-001\"]",
            )
            .replace("\"id\": \"T-A-001\"", "\"id\": \"C-API-001\"");
        let errors = errors_for(&fixture, &cross_kind);
        assert!(
            errors.iter().any(|e| e.contains("C-API-001")
                && e.contains("collides between contract")
                && e.contains(CATALOG_PATH)),
            "{errors:?}"
        );
    }

    #[test]
    fn broken_paths_selectors_and_obligations_are_rejected() {
        let fixture = Fixture::new();
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "\"file\": \"tests/a/live.rs\"",
                "\"file\": \"tests/missing.rs\"",
            ),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("file \"tests/missing.rs\" does not exist")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("test:live::third", "test:live::fourth"),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("selector \"test:live::fourth\" not found")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("literal:balanced", "literal:skewed"),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("selector \"literal:skewed\" not found")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("\"Thing::probe\"", "\"\""),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("obligations must be an array of non-empty strings")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "{\"path\": \"benches/b.rs\", \"kind\": \"bench\", \"features\": []}",
                "{\"path\": \"benches/ghost.rs\", \"kind\": \"bench\", \"features\": []}",
            ),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("target benches/ghost.rs: file does not exist")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("uncovered target benches/b.rs")),
            "{errors:?}"
        );

        // Hole 3 CLI fixtures: syntax-aware `fn:` and `literal:` selectors must
        // accept real AST items/code string literals and reject decoys in
        // comments, doc comments, attributes, raw strings, and macro templates.
        fs::write(
            fixture.root.join("benches/b.rs"),
            r##"
            // fn decoy_line_comment() {}
            /* fn decoy_block_comment() {} */
            /// fn decoy_doc_comment() {}
            /// "decoy_doc_literal"
            #[doc = "decoy_attr_literal"]
            #[allow(dead_code)]
            const DECOY_STR: &str = "fn decoy_in_string()";
            #[allow(dead_code)]
            const DECOY_RAW: &str = r#" "decoy_raw_literal" "#;
            macro_rules! decoy_macro {
                () => {
                    fn decoy_inside_macro() {}
                    const _: &str = "decoy_top_macro_literal";
                };
            }
            #[cfg(any())]
            mod disabled_mod {
                pub fn decoy_disabled_fn() {
                    let _ = "decoy_disabled_literal";
                }
            }
            #[cfg(false)]
            fn decoy_cfg_false_fn() {}
            #[cfg(feature = "extra")]
            fn gated_feature_fn() {
                let _ = "gated_feature_literal";
            }
            mod inner {
                pub fn nested_helper() {}
                pub fn same_name_helper() {}
            }
            mod other_inner {
                pub fn same_name_helper() {}
            }
            fn case(name: &str) {
                let _ = name;
                inner::nested_helper();
                inner::same_name_helper();
                other_inner::same_name_helper();
            }
            fn main() {
                macro_rules! nested_decoy_macro {
                    () => {
                        let _ = "decoy_nested_macro_literal";
                    };
                }
                if false {
                    macro_rules! deep_decoy_macro {
                        () => {
                            "decoy_deep_macro_literal"
                        };
                    }
                    let _ = deep_decoy_macro!();
                }
                #[cfg(any())]
                {
                    let _ = "decoy_disabled_block_literal";
                }
                #[cfg(any())]
                if true {
                    case("decoy_disabled_if_then");
                } else {
                    case("decoy_disabled_if_else_ghost");
                }
                let _ = {
                    #[cfg(any())]
                    if true {
                        case("decoy_local_disabled_if_then");
                    } else {
                        case("decoy_local_disabled_if_else_ghost");
                    }
                };
                if true {
                    case("enabled_if_then");
                } else {
                    case("enabled_if_else");
                }
                let _ = vec![
                    {
                        #[cfg(any())]
                        if true {
                            case("decoy_rep_if_then");
                        } else {
                            case("decoy_rep_if_else_ghost");
                        }
                        0_u8
                    };
                    1
                ];
                let _ = vec![
                    {
                        if true {
                            case("enabled_rep_if_then");
                        } else {
                            case("enabled_rep_if_else");
                        }
                        0_u8
                    };
                    1
                ];
                custom_raw_mac!(
                    #[cfg(any())]
                    if true {
                        case("decoy_raw_mac_then");
                    } else if false {
                        case("decoy_raw_mac_elseif");
                    } else {
                        case("decoy_raw_mac_else_ghost");
                    }
                    => raw_token_tail
                );
                custom_raw_mac!(
                    {
                        #[cfg(any())]
                        if true {
                            case("decoy_raw_block_then");
                        } else {
                            case("decoy_raw_block_ghost");
                        }
                        case("enabled_raw_block_live");
                    }
                    => raw_token_tail
                );
                custom_raw_mac!(
                    #[cfg(any())]
                    if { flag() } {
                        case("decoy_braced_cond_then");
                    } else {
                        case("decoy_braced_cond_else");
                    }
                    => case("enabled_after_braced_cond_dsl")
                );
                custom_raw_mac!(
                    #[cfg(any())]
                    if { flag() } {
                        case("decoy_braced_chain_then");
                    } else if { other() } {
                        case("decoy_braced_chain_elseif");
                    } else {
                        case("decoy_braced_chain_else");
                    }
                    => raw_token_tail
                );
                custom_raw_mac!(
                    if { flag() } {
                        case("enabled_braced_cond_then");
                    } else {
                        case("enabled_braced_cond_else");
                    }
                    => raw_token_tail
                );
                // "decoy_comment_literal"
                /* "decoy_block_literal" */
                let _ = format!("u32.factory_chunks_{}", 1);
                case("balanced");
            }
            "##,
        )
        .unwrap();
        let root_str = fixture.root.to_str().unwrap();
        let catalog_path = fixture.root.join(CATALOG_PATH);

        // Positive syntax-aware checks: real `fn:case`, `fn:inner::nested_helper`,
        // `fn:nested_helper`, qualified `fn:inner::same_name_helper`,
        // `fn:other_inner::same_name_helper`, `literal:balanced`,
        // `literal:enabled_if_else`, `literal:u32.factory_chunks_{}`.
        for valid_sel in [
            "fn:case",
            "fn:nested_helper",
            "fn:inner::nested_helper",
            "fn:inner::same_name_helper",
            "fn:other_inner::same_name_helper",
            "literal:balanced",
            "literal:enabled_if_then",
            "literal:enabled_if_else",
            "literal:enabled_rep_if_then",
            "literal:enabled_rep_if_else",
            "literal:enabled_raw_block_live",
            "literal:enabled_after_braced_cond_dsl",
            "literal:enabled_braced_cond_then",
            "literal:enabled_braced_cond_else",
            "literal:u32.factory_chunks_{}",
        ] {
            let cat = valid_catalog().replace("literal:balanced", valid_sel);
            fixture.write_catalog(&cat);
            let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
            assert_eq!(
                code,
                ExitCode::SUCCESS,
                "valid selector {valid_sel:?} should pass: {stdout}"
            );
            assert!(stderr.is_empty(), "{stderr}");
        }

        // Negative decoy checks via CLI: every decoy fails with exit 1, exact stdout
        // error naming case, selector, file, and catalog owner, empty stderr, and
        // byte-identical catalog file.
        for decoy in [
            "fn:decoy_line_comment",
            "fn:decoy_block_comment",
            "fn:decoy_doc_comment",
            "fn:decoy_in_string",
            "fn:decoy_inside_macro",
            "fn:decoy_disabled_fn",
            "fn:disabled_mod::decoy_disabled_fn",
            "fn:decoy_cfg_false_fn",
            "fn:",
            "literal:decoy_comment_literal",
            "literal:decoy_block_literal",
            "literal:decoy_doc_literal",
            "literal:decoy_attr_literal",
            "literal:decoy_raw_literal",
            "literal:decoy_top_macro_literal",
            "literal:decoy_nested_macro_literal",
            "literal:decoy_deep_macro_literal",
            "literal:decoy_disabled_literal",
            "literal:decoy_disabled_block_literal",
            "literal:decoy_disabled_if_then",
            "literal:decoy_disabled_if_else_ghost",
            "literal:decoy_local_disabled_if_then",
            "literal:decoy_local_disabled_if_else_ghost",
            "literal:decoy_rep_if_then",
            "literal:decoy_rep_if_else_ghost",
            "literal:decoy_raw_mac_then",
            "literal:decoy_raw_mac_elseif",
            "literal:decoy_raw_mac_else_ghost",
            "literal:decoy_raw_block_then",
            "literal:decoy_raw_block_ghost",
            "literal:decoy_braced_cond_then",
            "literal:decoy_braced_cond_else",
            "literal:decoy_braced_chain_then",
            "literal:decoy_braced_chain_elseif",
            "literal:decoy_braced_chain_else",
            "literal:",
        ] {
            let cat = valid_catalog().replace("literal:balanced", decoy);
            fixture.write_catalog(&cat);
            let before_bytes = fs::read(&catalog_path).unwrap();
            let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
            assert_eq!(
                code,
                ExitCode::from(1),
                "decoy selector {decoy:?} must fail: {stdout}"
            );
            assert!(stderr.is_empty(), "expected empty stderr: {stderr}");
            let expected_line = format!(
                "error: case B-B-002: selector {decoy:?} not found in benches/b.rs (catalog {CATALOG_PATH})"
            );
            assert!(
                stdout.lines().any(|line| line == expected_line),
                "stdout must report exact line {expected_line:?}: {stdout}"
            );
            assert_eq!(fs::read(&catalog_path).unwrap(), before_bytes);
        }

        // Ambiguous bare `fn:same_name_helper` (defined in two modules) must fail
        // and demand qualification.
        let cat = valid_catalog().replace("literal:balanced", "fn:same_name_helper");
        fixture.write_catalog(&cat);
        let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
        assert_eq!(code, ExitCode::from(1), "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        assert!(
            stdout.contains(
                "error: case B-B-002: selector \"fn:same_name_helper\" in benches/b.rs is ambiguous (use a module-qualified name) (catalog verification/metadata/catalog.json)"
            ),
            "ambiguous bare fn must report qualification error: {stdout}"
        );

        // Unconditional `cfg: "none"` claim targeting cfg-gated `fn:` or `literal:` must fail.
        for gated in ["fn:gated_feature_fn", "literal:gated_feature_literal"] {
            let cat = valid_catalog().replace("literal:balanced", gated);
            fixture.write_catalog(&cat);
            let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
            assert_eq!(code, ExitCode::from(1), "gated {gated} must fail: {stdout}");
            assert!(stderr.is_empty(), "{stderr}");
            assert!(
                stdout.contains(&format!(
                    "error: case B-B-002: selector {gated:?} in benches/b.rs is cfg-gated"
                )) && stdout.contains("cannot use cfg \"none\""),
                "gated selector {gated} must explain cfg mismatch: {stdout}"
            );
        }
    }

    #[test]
    fn missing_unknown_and_unreviewed_fields_are_rejected() {
        let fixture = Fixture::new();
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("\"scenario\": \"first probes the thing\", ", ""),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("case T-A-001: missing field \"scenario\"")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "\"cost\": \"fast\"",
                "\"cost\": \"fast\", \"owner\": \"me\"",
            ),
        );
        assert!(
            errors.iter().any(|e| e.contains("unknown field \"owner\"")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("\"status\": \"unreviewed\"", "\"status\": \"curated\""),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-002: curated case must reference a contract")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-002: curated case must name its oracle")),
            "{errors:?}"
        );
        let errors = errors_for(&fixture, &valid_catalog().replace("\"contracts\": [\"C-THING\"], \"oracle\": \"hand-expected\", \"scenario\": \"first", "\"contracts\": [\"C-NOPE\"], \"oracle\": \"hand-expected\", \"scenario\": \"first"));
        assert!(
            errors
                .iter()
                .any(|e| e.contains("unknown contract \"C-NOPE\"")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("frost-verification-catalog/1", "other/9"),
        );
        assert!(
            errors.iter().any(|e| e.contains("schema must be")),
            "{errors:?}"
        );
        let errors = errors_for(&fixture, "{\"schema\": \"frost-verification-catalog/1\",}");
        assert!(errors.iter().any(|e| e.contains("json:")), "{errors:?}");
        // Required provenance metadata: empty tags, a tag outside the
        // vocabulary, a malformed features type, and an unknown area.
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "\"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\"",
                "\"tags\": [], \"features\": 7, \"area\": \"kitchen\"",
            ),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-001: tags must be a non-empty array")),
            "{errors:?}"
        );
        assert!(errors.iter().any(|e| e.contains("T-A-001: features must be an array of strings or \"inherit\"")), "{errors:?}");
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-001: area must be one of")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace("\"tags\": [\"unreviewed\"]", "\"tags\": [\"made-up\"]"),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-002: tag \"made-up\" not in the controlled vocabulary")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "\"provenance\": \"discovery:scaffold\"",
                "\"provenance\": \"\"",
            ),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-002: provenance must be a non-empty string")),
            "{errors:?}"
        );
        let errors = errors_for(
            &fixture,
            &valid_catalog().replace(
                "\"timing\": \"operation\", \"control\": \"std_count\"}",
                "\"timing\": \"guess\"}",
            ),
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("B-B-002: benchmark timing must be one of")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("B-B-002: benchmark control must name")),
            "{errors:?}"
        );
    }

    #[test]
    fn scaffold_adds_only_uncovered_entries_and_check_then_passes() {
        let fixture = Fixture::new();
        fixture.write_catalog(
            r#"{
  "schema": "frost-verification-catalog/1",
  "contracts": [],
  "targets": [{"path": "tests/a.rs", "kind": "test", "features": []}],
  "cases": [
    {"id": "T-A-007", "file": "tests/a.rs", "selector": "test:first", "status": "unreviewed", "kind": "unreviewed", "tags": ["unreviewed"], "features": "inherit", "area": "family", "provenance": "discovery:scaffold", "contracts": [], "oracle": "unreviewed", "scenario": "scaffold", "seed": "unreviewed"}
  ]
}
"#,
        );
        let before = check(&fixture.root);
        assert!(before.errors.iter().any(|e| e.contains("uncovered case")));
        assert_eq!(scaffold(&fixture.root).unwrap(), 6);
        let after = check(&fixture.root);
        assert_eq!(after.errors, Vec::<String>::new());
        assert_eq!((after.cases, after.scaffolded), (5, 5));
        let text = fs::read_to_string(fixture.root.join(CATALOG_PATH)).unwrap();
        assert!(text.contains("\"T-A-008\""), "continues numbering: {text}");
        assert!(text.contains("\"B-B-001\""));
        assert_eq!(scaffold(&fixture.root).unwrap(), 0);
    }
    /// A virtual workspace: a root catalog that defines the contract and one
    /// member with its own catalog, whose paths are relative to the member.
    fn workspace_fixture() -> Fixture {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("frost-catalog-ws-{}-{n}", std::process::id()));
        let member = root.join("crates/member");
        fs::create_dir_all(member.join("src")).unwrap();
        fs::create_dir_all(member.join("tests")).unwrap();
        fs::create_dir_all(member.join("verification/metadata")).unwrap();
        fs::create_dir_all(root.join("verification/metadata")).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/x.md"), "fixture contract\n").unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n[[package]]\nname = \"member\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            member.join("Cargo.toml"),
            "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(member.join("src/lib.rs"), "pub fn probe() {}\n").unwrap();
        fs::write(
            member.join("tests/a.rs"),
            "#[test]\nfn first() {}\n#[test]\nfn second() {}\n",
        )
        .unwrap();
        fs::write(
            root.join(CATALOG_PATH),
            r#"{
  "schema": "frost-verification-catalog/1",
  "contracts": [
    {"id": "C-THING", "title": "Thing probes", "source": "docs/x.md", "obligations": ["Thing"]}
  ],
  "targets": [],
  "cases": []
}"#,
        )
        .unwrap();
        fs::write(
            member.join(CATALOG_PATH),
            r#"{
  "schema": "frost-verification-catalog/1",
  "contracts": [],
  "targets": [
    {"path": "src/lib.rs", "kind": "lib", "features": []},
    {"path": "tests/a.rs", "kind": "test", "features": []}
  ],
  "cases": [
    {"id": "T-LIB-001", "target": "src/lib.rs", "cfg": "none", "cost": "unreviewed", "file": "src/lib.rs", "selector": "target", "status": "unreviewed", "kind": "unreviewed", "tags": ["unreviewed", "integration"], "features": "inherit", "area": "family", "provenance": "discovery:scaffold", "contracts": [], "oracle": "unreviewed", "scenario": "scaffold: target", "seed": "unreviewed"},
    {"id": "T-A-001", "target": "tests/a.rs", "cfg": "none", "file": "tests/a.rs", "selector": "test:first", "status": "curated", "kind": "contract", "tags": ["integration"], "features": "inherit", "area": "family", "provenance": "src/lib.rs probe", "contracts": ["C-THING"], "oracle": "hand-expected", "scenario": "first probes the thing", "seed": "none", "cost": "fast"}
  ]
}"#,
        )
        .unwrap();
        Fixture { root }
    }

    #[test]
    fn member_catalogs_merge_with_the_root_catalog() {
        let fixture = workspace_fixture();
        // The member's second test has no record yet.
        let errors = check(&fixture.root).errors;
        assert!(
            errors
                .iter()
                .any(|e| e.contains("crates/member/tests/a.rs") && e.contains("second")),
            "{errors:?}"
        );
        // Scaffolding writes it to the member's file, relative to the member,
        // and the member's case may cite the root's contract.
        assert_eq!(scaffold(&fixture.root).unwrap(), 1);
        let member =
            fs::read_to_string(fixture.root.join("crates/member").join(CATALOG_PATH)).unwrap();
        assert!(member.contains("\"T-A-002\""), "{member}");
        assert!(member.contains("\"file\": \"tests/a.rs\""), "{member}");
        assert!(!member.contains("crates/member"), "{member}");
        let root = fs::read_to_string(fixture.root.join(CATALOG_PATH)).unwrap();
        assert!(!root.contains("T-A-002"), "{root}");
        let report = check(&fixture.root);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.cases, 3);
    }

    #[test]
    fn case_ids_are_unique_across_catalog_files() {
        let fixture = workspace_fixture();
        let path = fixture.root.join(CATALOG_PATH);
        let root = fs::read_to_string(&path).unwrap().replace(
            "\"cases\": []",
            "\"cases\": [{\"id\": \"T-A-001\", \"target\": \"crates/member/tests/a.rs\", \"cfg\": \"none\", \"file\": \"crates/member/tests/a.rs\", \"selector\": \"test:second\", \"status\": \"curated\", \"kind\": \"contract\", \"tags\": [\"integration\"], \"features\": \"inherit\", \"area\": \"family\", \"provenance\": \"docs/x.md\", \"contracts\": [\"C-THING\"], \"oracle\": \"hand-expected\", \"scenario\": \"second probes the thing\", \"seed\": \"none\", \"cost\": \"fast\"}]",
        );
        fs::write(&path, root).unwrap();
        let errors = check(&fixture.root).errors;
        assert!(
            errors
                .iter()
                .any(|e| e.contains("T-A-001") && e.contains("duplicate")),
            "{errors:?}"
        );

        // Hole 2 CLI fixture: identical `C-API-001` as a contract in root catalog
        // and as a case in member catalog must exit 1 naming BOTH catalog owners
        // and leave fixture files byte-unchanged.
        let ws = workspace_fixture();
        let root_path = ws.root.join(CATALOG_PATH);
        let member_path = ws.root.join("crates/member").join(CATALOG_PATH);
        let root_text = fs::read_to_string(&root_path)
            .unwrap()
            .replace("\"id\": \"C-THING\"", "\"id\": \"C-API-001\"");
        fs::write(&root_path, root_text).unwrap();
        let member_text = fs::read_to_string(&member_path)
            .unwrap()
            .replace(
                "\"contracts\": [\"C-THING\"]",
                "\"contracts\": [\"C-API-001\"]",
            )
            .replace("\"id\": \"T-A-001\"", "\"id\": \"C-API-001\"");
        fs::write(&member_path, member_text).unwrap();
        let root_before = fs::read(&root_path).unwrap();
        let member_before = fs::read(&member_path).unwrap();
        let (code, stdout, stderr) =
            run_cli_capture(&["check", "--root", ws.root.to_str().unwrap()]);
        assert_eq!(code, ExitCode::from(1), "{stdout}");
        assert!(stderr.is_empty(), "expected empty stderr: {stderr}");
        let expected_collision = "error: duplicate id \"C-API-001\": collides between contract in verification/metadata/catalog.json and case in crates/member/verification/metadata/catalog.json";
        assert!(
            stdout.lines().any(|line| line == expected_collision),
            "cross-kind collision must match exact full diagnostic line {expected_collision:?}: {stdout}"
        );
        assert_eq!(fs::read(&root_path).unwrap(), root_before);
        assert_eq!(fs::read(&member_path).unwrap(), member_before);

        // A6-L1 package stale-selector fixture: assert exact catalog owner, case ID,
        // selector, and source path while preserving file bytes.
        let ws2 = workspace_fixture();
        assert_eq!(scaffold(&ws2.root).unwrap(), 1);
        let mpath = ws2.root.join("crates/member").join(CATALOG_PATH);
        let mtext = fs::read_to_string(&mpath)
            .unwrap()
            .replace("test:second", "test:vanished_case");
        fs::write(&mpath, mtext).unwrap();
        let mbefore = fs::read(&mpath).unwrap();
        let (code, stdout, stderr) =
            run_cli_capture(&["check", "--root", ws2.root.to_str().unwrap()]);
        assert_eq!(code, ExitCode::from(1), "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        let expected_stale = "error: case T-A-002: selector \"test:vanished_case\" not found in crates/member/tests/a.rs (catalog crates/member/verification/metadata/catalog.json)";
        assert!(
            stdout.lines().any(|line| line == expected_stale),
            "stale package selector must match {expected_stale:?}: {stdout}"
        );
        assert_eq!(fs::read(&mpath).unwrap(), mbefore);
    }

    #[test]
    fn require_curated_rejects_reopened_scaffold_and_uncurated_contract() {
        let ws = workspace_fixture();
        assert_eq!(scaffold(&ws.root).unwrap(), 1);
        let root_str = ws.root.to_str().unwrap();

        // Plain `check` allows the valid scaffold authoring fixture (2 unreviewed cases).
        let (code, stdout, stderr) = run_cli_capture(&["check", "--root", root_str]);
        assert_eq!(code, ExitCode::SUCCESS, "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        assert!(stdout.contains("scaffolded 2"), "{stdout}");

        // `--require-curated` rejects the unreviewed cases naming their IDs & owner.
        let (code, stdout, stderr) =
            run_cli_capture(&["check", "--root", root_str, "--require-curated"]);
        assert_eq!(code, ExitCode::from(1), "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        assert!(
            stdout.contains(
                "error: unreviewed case T-A-002 in crates/member/verification/metadata/catalog.json"
            ) && stdout.contains(
                "error: unreviewed case T-LIB-001 in crates/member/verification/metadata/catalog.json"
            ),
            "must name unreviewed case IDs and owner: {stdout}"
        );

        // Curating both reopened cases makes `--require-curated` pass.
        let mpath = ws.root.join("crates/member").join(CATALOG_PATH);
        let curated = fs::read_to_string(&mpath)
            .unwrap()
            .replace("\"status\": \"unreviewed\"", "\"status\": \"curated\"")
            .replace("\"kind\": \"unreviewed\"", "\"kind\": \"contract\"")
            .replace(
                "\"tags\": [\"unreviewed\", \"integration\"]",
                "\"tags\": [\"integration\"]",
            )
            .replace(
                "\"tags\": [\n        \"unreviewed\",\n        \"integration\"\n      ]",
                "\"tags\": [\"integration\"]",
            )
            .replace("\"cost\": \"unreviewed\"", "\"cost\": \"fast\"")
            .replace("\"seed\": \"unreviewed\"", "\"seed\": \"none\"")
            .replace(
                "\"contracts\": [],\n      \"oracle\": \"unreviewed\"",
                "\"contracts\": [\"C-THING\"],\n      \"oracle\": \"hand-expected\"",
            )
            .replace(
                "\"contracts\": [], \"oracle\": \"unreviewed\"",
                "\"contracts\": [\"C-THING\"], \"oracle\": \"hand-expected\"",
            );
        fs::write(&mpath, curated).unwrap();
        let (code, stdout, stderr) =
            run_cli_capture(&["check", "--root", root_str, "--require-curated"]);
        assert_eq!(code, ExitCode::SUCCESS, "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");

        // `--require-curated` on non-`check` subcommand exits 2 with usage error.
        let (code, _stdout, stderr) =
            run_cli_capture(&["scaffold", "--root", root_str, "--require-curated"]);
        assert_eq!(code, ExitCode::from(2));
        assert!(stderr.contains("--require-curated"), "{stderr}");
    }

    #[test]
    fn api_obligations_validator_enforces_unified_schema_and_aggregates() {
        let ws = workspace_fixture();
        assert_eq!(scaffold(&ws.root).unwrap(), 1);
        let ob_dir = ws.root.join(API_OBLIGATIONS_DIR);
        fs::create_dir_all(&ob_dir).unwrap();

        let write_valid_obligations = |dir: &Path| {
            fs::write(
                dir.join("index.json"),
                r#"{
                  "schema": "frost-api-obligations-index/v1",
                  "status_vocabulary": ["covered", "partial", "uncovered", "waived", "not-applicable"],
                  "evidence_types": ["compile-pass", "compile-fail", "host-runtime", "miri", "loom", "embedded-build"],
                  "all_packages_summary": {
                    "total_packages": 1,
                    "total_obligations": 1,
                    "covered": 1,
                    "partial": 0,
                    "uncovered": 0,
                    "waived": 0,
                    "not_applicable": 0
                  },
                  "public_library_summary": {
                    "total_packages": 1,
                    "total_obligations": 1,
                    "covered": 1,
                    "partial": 0,
                    "uncovered": 0,
                    "waived": 0,
                    "not_applicable": 0
                  },
                  "packages": [
                    {
                      "package": "member",
                      "crate_name": "member",
                      "tier": "tier-2",
                      "public_library_credit": true,
                      "file": "member.json",
                      "catalog": "crates/member/verification/metadata/catalog.json"
                    }
                  ]
                }"#,
            )
            .unwrap();
            fs::write(
                dir.join("member.json"),
                r#"{
                  "schema": "frost-api-obligations/v1",
                  "package": "member",
                  "crate_name": "member",
                  "tier": "tier-2",
                  "role": "test member",
                  "public_library_credit": true,
                  "catalog_path": "crates/member/verification/metadata/catalog.json",
                  "baseline_pin": "deadbeef",
                  "catalog_summary": { "total_cases": 2, "curated": 1, "unreviewed": 1 },
                  "status_counts": { "covered": 1, "partial": 0, "uncovered": 0, "waived": 0, "not_applicable": 0 },
                  "obligations": [
                    {
                      "obligation_id": "OBL-MEM-001",
                      "item_path": "member::first",
                      "implementation_path": "crates/member/src/lib.rs",
                      "promise": "first works",
                      "category": "core",
                      "contract_id": "C-THING",
                      "contract_source": "docs/x.md",
                      "profile": "default",
                      "target": "host-tests",
                      "status": "covered",
                      "evidence": [
                        {
                          "case_id": "T-A-001",
                          "package": "member",
                          "target": "tests/a.rs",
                          "selector": "test:first",
                          "evidence_type": "host-runtime",
                          "assertion_location": "crates/member/tests/a.rs",
                          "oracle_and_bound": "hand-expected",
                          "features": [],
                          "cfg": "none",
                          "run_receipt": "passed"
                        }
                      ],
                      "gap": null,
                      "waiver": null
                    }
                  ]
                }"#,
            )
            .unwrap();
        };

        // Valid unified obligations pass.
        write_valid_obligations(&ob_dir);
        let report = check(&ws.root);
        assert!(report.errors.is_empty(), "{:?}", report.errors);

        // 1. Legacy `evidence_kind` / `"host-test"` rejected.
        let legacy = fs::read_to_string(ob_dir.join("member.json"))
            .unwrap()
            .replace(
                "\"evidence_type\": \"host-runtime\"",
                "\"evidence_kind\": \"host-test\"",
            );
        fs::write(ob_dir.join("member.json"), legacy).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e.contains("forbidden legacy field \"evidence_kind\"")),
            "{errs:?}"
        );

        // 2. Unknown disposition rejected.
        write_valid_obligations(&ob_dir);
        let bad_status = fs::read_to_string(ob_dir.join("member.json"))
            .unwrap()
            .replace("\"status\": \"covered\"", "\"status\": \"deferred\"");
        fs::write(ob_dir.join("member.json"), bad_status).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e.contains("unknown status \"deferred\"")),
            "{errs:?}"
        );

        // 3. Stale materialized count in index.json rejected.
        write_valid_obligations(&ob_dir);
        let stale = fs::read_to_string(ob_dir.join("index.json"))
            .unwrap()
            .replace("\"covered\": 1", "\"covered\": 99");
        fs::write(ob_dir.join("index.json"), stale).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e.contains("all_packages_summary.covered")),
            "{errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("public_library_summary.covered")),
            "{errs:?}"
        );

        // 4. Missing workspace package rejected.
        write_valid_obligations(&ob_dir);
        let missing_pkg = fs::read_to_string(ob_dir.join("index.json"))
            .unwrap()
            .replace("\"package\": \"member\"", "\"package\": \"ghost\"");
        fs::write(ob_dir.join("index.json"), missing_pkg).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e.contains("missing workspace package \"member\"")),
            "{errs:?}"
        );

        // 5. Full (package, target, selector) tuple mismatch with valid case_id rejected.
        write_valid_obligations(&ob_dir);
        let bad_sel = fs::read_to_string(ob_dir.join("member.json"))
            .unwrap()
            .replace(
                "\"selector\": \"test:first\"",
                "\"selector\": \"test:misspelled\"",
            );
        fs::write(ob_dir.join("member.json"), bad_sel).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter().any(|e| e.contains(
                "selector Some(\"test:misspelled\") disagrees with catalog selector \"test:first\""
            )),
            "{errs:?}"
        );

        write_valid_obligations(&ob_dir);
        let bad_tgt = fs::read_to_string(ob_dir.join("member.json"))
            .unwrap()
            .replace(
                "\"target\": \"tests/a.rs\"",
                "\"target\": \"tests/wrong.rs\"",
            );
        fs::write(ob_dir.join("member.json"), bad_tgt).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter().any(|e| e.contains(
                "target Some(\"tests/wrong.rs\") disagrees with catalog target \"tests/a.rs\""
            )),
            "{errs:?}"
        );

        // 6. Covered obligation with `evidence: null` or `evidence: []` rejected.
        write_valid_obligations(&ob_dir);
        let orig_member = fs::read_to_string(ob_dir.join("member.json")).unwrap();
        let ev_start = orig_member.find("\"evidence\": [").unwrap();
        let ev_end = orig_member
            .find(",\n                      \"gap\":")
            .unwrap();
        let null_ev = format!(
            "{}\"evidence\": null{}",
            &orig_member[..ev_start],
            &orig_member[ev_end..]
        );
        fs::write(ob_dir.join("member.json"), null_ev).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e.contains("field \"evidence\" must be an array")),
            "{errs:?}"
        );

        let empty_ev = format!(
            "{}\"evidence\": []{}",
            &orig_member[..ev_start],
            &orig_member[ev_end..]
        );
        fs::write(ob_dir.join("member.json"), empty_ev).unwrap();
        let errs = check(&ws.root).errors;
        assert!(
            errs.iter()
                .any(|e| e
                    .contains("covered obligation OBL-MEM-001 must have non-empty evidence array")),
            "{errs:?}"
        );

        // 7. `--require-obligations` fails loudly when `api-obligations/index.json` is absent.
        let root_str = ws.root.to_str().unwrap();
        fs::remove_file(ob_dir.join("index.json")).unwrap();
        let (code, stdout, stderr) =
            run_cli_capture(&["check", "--root", root_str, "--require-obligations"]);
        assert_eq!(code, ExitCode::from(1), "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        assert!(
            stdout.contains(
                "error: missing required api-obligations index: verification/crate-standards-validation/api-obligations/index.json"
            ),
            "missing required obligations index must report exact path: {stdout}"
        );
        let (code, _stdout, stderr) =
            run_cli_capture(&["scaffold", "--root", root_str, "--require-obligations"]);
        assert_eq!(code, ExitCode::from(2));
        assert!(stderr.contains("--require-obligations"), "{stderr}");
    }

    #[test]
    fn rewrite_catalog_parity_validates_fields_and_rejects_adjacent_mutations() {
        let rust_source = r#"
pub const REWRITE_CONTRACTS: &[RewriteContract] = &[
    RewriteContract {
        id: "REWRITE-SET-IDEM-UNION",
        rule: RewriteRule::IdempotentUnion,
        equation: "A ∪ A -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A",
        proof_summary: "Left operand is A",
        counterexample: "Distinct metadata tags",
        fallback: "Keep Union(L, R)",
    },
    RewriteContract {
        id: "REWRITE-SET-IDEM-INTER",
        rule: RewriteRule::IdempotentIntersection,
        equation: "A ∩ A -> A",
        observation_profile: ObservationProfile::RepresentativePreserving,
        preconditions: "Both operands refer to the identical pinned immutable node A",
        proof_summary: "Every element of A matches A",
        counterexample: "Distinct metadata tags keep left",
        fallback: "Keep Intersection(L, R)",
    },
];
"#;
        let valid_catalog = r#"{
  "rewrites": [
    {
      "id": "REWRITE-SET-IDEM-UNION",
      "equation": "A ∪ A -> A",
      "observation_profile": "RepresentativePreserving",
      "preconditions": "Both operands refer to the identical pinned immutable node A",
      "proof_summary": "Left operand is A",
      "counterexample": "Distinct metadata tags",
      "fallback": "Keep Union(L, R)"
    },
    {
      "id": "REWRITE-SET-IDEM-INTER",
      "equation": "A ∩ A -> A",
      "observation_profile": "RepresentativePreserving",
      "preconditions": "Both operands refer to the identical pinned immutable node A",
      "proof_summary": "Every element of A matches A",
      "counterexample": "Distinct metadata tags keep left",
      "fallback": "Keep Intersection(L, R)"
    }
  ]
}"#;
        let mut errs = Vec::new();
        validate_rewrite_catalog_contents(valid_catalog, rust_source, &mut errs);
        assert!(errs.is_empty(), "valid parity fixture failed: {errs:?}");

        // Negative control 1: corrupt ONLY IDEM-UNION precondition while adjacent
        // IDEM-INTER still holds the identical string. Must fail!
        let corrupted_first = valid_catalog.replacen(
            "Both operands refer to the identical pinned immutable node A",
            "CORRUPTED precondition of the exact same byte length 1234567",
            1,
        );
        let mut errs = Vec::new();
        validate_rewrite_catalog_contents(&corrupted_first, rust_source, &mut errs);
        assert!(
            errs.iter()
                .any(|e| e.contains("REWRITE-SET-IDEM-UNION") && e.contains("preconditions")),
            "adjacent-record mutation must be rejected: {errs:?}"
        );

        // Negative control 2: duplicate ID in catalog must fail.
        let dup_catalog = valid_catalog.replacen(
            "\"id\": \"REWRITE-SET-IDEM-INTER\"",
            "\"id\": \"REWRITE-SET-IDEM-UNION\"",
            1,
        );
        let mut errs = Vec::new();
        validate_rewrite_catalog_contents(&dup_catalog, rust_source, &mut errs);
        assert!(
            errs.iter().any(|e| e.contains("duplicate rewrite id")),
            "duplicate id must be rejected: {errs:?}"
        );

        // Negative control 3: extra ID in catalog must fail.
        let extra_catalog = valid_catalog.replace(
            "  ]\n}",
            ",{\"id\":\"REWRITE-SET-EXTRA\",\"equation\":\"x\",\"observation_profile\":\"MembershipOnly\",\"preconditions\":\"p\",\"proof_summary\":\"s\",\"counterexample\":\"c\",\"fallback\":\"f\"}]}",
        );
        let mut errs = Vec::new();
        validate_rewrite_catalog_contents(&extra_catalog, rust_source, &mut errs);
        assert!(
            errs.iter()
                .any(|e| e.contains("extra rewrite id") && e.contains("REWRITE-SET-EXTRA")),
            "extra id must be rejected: {errs:?}"
        );

        // Negative control 4: field mismatch on equation/profile/proof/counterexample/fallback.
        for (old, new, field) in [
            ("A ∪ A -> A", "A ∪ A -> B", "equation"),
            ("RepresentativePreserving", "MembershipOnly", "observation_profile"),
            ("Left operand is A", "Wrong proof", "proof_summary"),
            ("Distinct metadata tags", "Wrong counterexample", "counterexample"),
            ("Keep Union(L, R)", "Drop", "fallback"),
        ] {
            let mutated = valid_catalog.replacen(old, new, 1);
            let mut errs = Vec::new();
            validate_rewrite_catalog_contents(&mutated, rust_source, &mut errs);
            assert!(
                errs.iter()
                    .any(|e| e.contains("REWRITE-SET-IDEM-UNION") && e.contains(field)),
                "mutated {field} must be rejected: {errs:?}"
            );
        }

        // Negative control 5 (end-to-end `check(&ws.root)` filesystem wrapper):
        // both absent skips cleanly (isolated non-workspace fixtures),
        // catalog-without-source fails with missing source path, and
        // source-without-catalog fails with missing catalog path.
        let both_absent = workspace_fixture();
        let errs = check(&both_absent.root).errors;
        assert!(
            !errs.iter().any(|e| e.contains("rewrite")),
            "both absent must skip rewrite parity cleanly: {errs:?}"
        );

        let catalog_only = workspace_fixture();
        let cat_path = catalog_only.root.join(ALGEBRA_CATALOG_PATH);
        fs::create_dir_all(cat_path.parent().unwrap()).unwrap();
        fs::write(&cat_path, valid_catalog).unwrap();
        let errs = check(&catalog_only.root).errors;
        assert!(
            errs.iter().any(|e| e.contains(REWRITE_SOURCE_PATH)),
            "catalog present without canonical Rust source must fail check(): {errs:?}"
        );

        let source_only = workspace_fixture();
        let src_path = source_only.root.join(REWRITE_SOURCE_PATH);
        fs::create_dir_all(src_path.parent().unwrap()).unwrap();
        fs::write(&src_path, rust_source).unwrap();
        let mut errs = Vec::new();
        validate_rewrite_catalog(&source_only.root, &mut errs);
        assert!(
            errs.iter().any(|e| e.contains(ALGEBRA_CATALOG_PATH)),
            "canonical Rust source without algebra catalog must fail: {errs:?}"
        );
    }
}
