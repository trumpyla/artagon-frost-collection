//! Subprocess contract tests for `frost_test_support::bench` environment
//! semantics (`FROST_BENCH_LIST`, `FROST_BENCH_QUICK`, `FROST_BENCH_FILTER`,
//! in-band quick-mode CSV marker, exit-2 zero-match `finish()`) plus a
//! workspace-wide mechanical check that every shared-harness benchmark binary
//! calls `finish()`.
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use frost_test_support::bench;

fn run_probe(mode: &str, envs: &[(&str, &str)]) -> std::process::Output {
    let exe = std::env::current_exe().expect("current test executable");
    let mut cmd = Command::new(exe);
    cmd.arg("--exact")
        .arg("bench_harness_env_contract_subprocess_probe")
        .arg("--nocapture")
        .env_remove("FROST_BENCH_LIST")
        .env_remove("FROST_BENCH_QUICK")
        .env_remove("FROST_BENCH_FILTER")
        .env_remove("FROST_BENCH_TAGS")
        .env_remove("FROST_BENCH_SCALING")
        .env_remove("FROST_BENCH_PKG")
        .env("FROST_BENCH_SUBPROCESS_PROBE", mode);
    for &(k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn subprocess probe")
}

#[allow(
    clippy::too_many_lines,
    reason = "single subprocess harness probe dispatches parent assertions and child modes"
)]
#[test]
fn bench_harness_env_contract_subprocess_probe() {
    let Ok(mode) = std::env::var("FROST_BENCH_SUBPROCESS_PROBE") else {
        // Parent driver mode: exercise every environment contract in clean subprocesses.
        for bad_list in ["", "0", "true", "yes"] {
            let out = run_probe("check_listing_false", &[("FROST_BENCH_LIST", bad_list)]);
            assert!(
                out.status.success(),
                "FROST_BENCH_LIST={bad_list:?} must not activate listing: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        for bad_quick in ["", "0", "true", "yes"] {
            let out = run_probe("check_listing_false", &[("FROST_BENCH_QUICK", bad_quick)]);
            assert!(
                out.status.success(),
                "FROST_BENCH_QUICK={bad_quick:?} must not activate quick mode: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let out = run_probe(
            "check_listing_overrides_quick",
            &[("FROST_BENCH_LIST", "1"), ("FROST_BENCH_QUICK", "1")],
        );
        assert!(
            out.status.success(),
            "FROST_BENCH_LIST=1 must override FROST_BENCH_QUICK=1: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );

        let out = run_probe("check_quick_header", &[("FROST_BENCH_QUICK", "1")]);
        assert!(
            out.status.success(),
            "FROST_BENCH_QUICK=1 header probe failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout
                .contains("# frost-bench mode=quick publishable=false\ncase,iterations,median_ns,"),
            "quick mode must emit in-band non-publishable CSV marker before CSV header; got:\n{stdout}"
        );

        let out = run_probe(
            "check_zero_match_exit_2",
            &[("FROST_BENCH_FILTER", "definitely_no_matching_bench_case")],
        );
        assert_eq!(
            out.status.code(),
            Some(2),
            "zero-match finish() must exit 2; got status={:?}, stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("matched zero benchmark cases"),
            "zero-match finish() must report diagnostic on stderr; got: {stderr:?}"
        );

        let out = run_probe(
            "check_matched_finish_ok",
            &[("FROST_BENCH_FILTER", "probe.case.alpha")],
        );
        assert!(
            out.status.success(),
            "matched filter finish() must exit 0: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );

        // Structured FROST_BENCH_TAGS grammar: AND (;), OR (+), negation (no:), repeated tag=, ANDed with filter.
        let out = run_probe(
            "check_tags_match",
            &[(
                "FROST_BENCH_TAGS",
                "family=ordered_map+hash_map;op=lookup;size=4096+65536;role=no:control;tag=ordered;tag=normal",
            )],
        );
        assert!(
            out.status.success(),
            "structured FROST_BENCH_TAGS match probe failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );

        // ANDed with FROST_BENCH_FILTER: mismatch yields exit 2.
        let out = run_probe(
            "check_tags_and_filter_zero_match",
            &[
                ("FROST_BENCH_FILTER", "hash_map"),
                ("FROST_BENCH_TAGS", "family=ordered_map;role=frost"),
            ],
        );
        assert_eq!(out.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("matched zero benchmark cases"),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );

        // Invalid syntax and unknown tag keys must exit 2.
        for bad_tags in [
            "unknown_key=foo",
            "family=",
            "=foo",
            "family=ordered_map;;op=lookup",
            "family=ordered_map;",
            "no:role=no:control",
            "family=a+no:b",
            "size=not_a_number",
            "hit_rate=101",
            "family=foo bar",
        ] {
            let out = run_probe("check_tags_invalid", &[("FROST_BENCH_TAGS", bad_tags)]);
            assert_eq!(
                out.status.code(),
                Some(2),
                "invalid FROST_BENCH_TAGS={bad_tags:?} must exit 2; got {:?}, stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
        }

        // Opt-in scaling tier: skipped by default, runs with FROST_BENCH_SCALING=1 or tier=scaling, always listed.
        let out = run_probe("check_scaling_default_skipped", &[]);
        assert!(
            out.status.success(),
            "scaling default skip failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let out = run_probe("check_scaling_opted_in", &[("FROST_BENCH_SCALING", "1")]);
        assert!(
            out.status.success(),
            "scaling opt-in failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let out = run_probe(
            "check_scaling_via_tag",
            &[("FROST_BENCH_TAGS", "tier=scaling;tag=non_pow2")],
        );
        assert!(
            out.status.success(),
            "scaling via tag failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let out = run_probe("check_scaling_listed", &[("FROST_BENCH_LIST", "1")]);
        assert!(
            out.status.success(),
            "scaling list failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("case\tscaling.ordered_map.n1000.frost.lookup.hit_50\toperation"),
            "scaling case must appear in FROST_BENCH_LIST=1 output:\n{stdout}"
        );
        return;
    };

    // Child probe mode.
    bench::reset_executed_cases();
    match mode.as_str() {
        "check_listing_false" => {
            assert!(!bench::listing());
            assert!(!bench::quick_mode());
        }
        "check_listing_overrides_quick" => {
            assert!(bench::listing());
            assert!(!bench::quick_mode());
        }
        "check_quick_header" => {
            assert!(!bench::listing());
            assert!(bench::quick_mode());
            bench::header();
        }
        "check_zero_match_exit_2" => {
            bench::measure("probe.case.alpha", 1, || 1);
            bench::finish();
        }
        "check_matched_finish_ok" => {
            bench::measure("probe.case.alpha", 1, || 1);
            assert_eq!(bench::executed_cases(), 1);
            bench::finish();
        }
        "check_tags_match" => {
            bench::measure("normal.ordered_map.n4096.frost.lookup.hit_50", 1, || 1);
            bench::measure("normal.ordered_map.n4096.std.lookup.hit_50", 1, || 1);
            bench::measure("normal.hash_map.n4096.frost.lookup.hit_50", 1, || 1);
            assert_eq!(bench::executed_cases(), 1);
            bench::finish();
        }
        "check_tags_and_filter_zero_match" => {
            bench::measure("normal.ordered_map.n4096.frost.lookup.hit_50", 1, || 1);
            bench::measure("normal.hash_map.n4096.frost.lookup.hit_50", 1, || 1);
            bench::finish();
        }
        "check_tags_invalid" => {
            bench::header();
            bench::measure("normal.ordered_map.n4096.frost.lookup.hit_50", 1, || 1);
            bench::finish();
        }
        "check_scaling_default_skipped" => {
            assert!(!bench::scaling_mode());
            bench::measure("normal.ordered_map.n64.frost.lookup.hit_50", 1, || 1);
            bench::measure("scaling.ordered_map.n1000.frost.lookup.hit_50", 1, || 1);
            assert_eq!(bench::executed_cases(), 1);
            bench::finish();
        }
        "check_scaling_opted_in" => {
            assert!(bench::scaling_mode());
            bench::measure("scaling.ordered_map.n1000.frost.lookup.hit_50", 1, || 1);
            assert_eq!(bench::executed_cases(), 1);
            bench::finish();
        }
        "check_scaling_via_tag" => {
            assert!(bench::scaling_mode());
            bench::measure("normal.ordered_map.n64.frost.lookup.hit_50", 1, || 1);
            bench::measure("scaling.ordered_map.n1000.frost.lookup.hit_50", 1, || 1);
            assert_eq!(bench::executed_cases(), 1);
            bench::finish();
        }
        "check_scaling_listed" => {
            assert!(bench::listing());
            assert!(bench::scaling_mode());
            bench::measure("scaling.ordered_map.n1000.frost.lookup.hit_50", 1, || 1);
            bench::finish();
        }
        other => panic!("unknown subprocess probe mode: {other}"),
    }
}

#[test]
fn every_workspace_bench_target_using_shared_harness_calls_finish() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let crates_dir = manifest_dir
        .parent()
        .expect("crates/ directory")
        .to_path_buf();

    let mut checked = 0_usize;
    let mut missing = Vec::new();

    for entry in fs::read_dir(&crates_dir).expect("read crates/") {
        let benches_dir = entry.expect("crate dir entry").path().join("benches");
        if !benches_dir.is_dir() {
            continue;
        }
        for file_entry in fs::read_dir(&benches_dir).expect("read benches/") {
            let path = file_entry.expect("bench file entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let source = fs::read_to_string(&path).expect("read bench source");
            if !source.contains("frost_test_support") {
                continue;
            }
            checked += 1;
            let has_finish = source.lines().any(|raw| {
                let code = raw.split("//").next().unwrap_or("").trim();
                code == "support::finish();"
                    || code == "bench::finish();"
                    || code == "frost_test_support::bench::finish();"
                    || code.contains("process::exit(2)")
            });
            if !has_finish {
                missing.push(path.display().to_string());
            }
        }
    }

    assert!(
        checked >= 21,
        "expected at least 21 workspace benchmark targets using frost_test_support::bench, found {checked}"
    );
    assert!(
        missing.is_empty(),
        "shared-harness benchmark targets missing finish() / exit(2) guard: {missing:?}"
    );
}

#[test]
fn paired_adaptive_extend_interleaved_selector_matches_both_frost_and_control() {
    let filter = bench::BenchTagFilter::parse("family=adaptive;size=4096;op=extend_interleaved")
        .expect("valid selector");
    let frost_meta = bench::derive_case_meta(
        Some("frost-stored"),
        "adaptive.sorted_threshold_8192.extend_interleaved_4096",
    );
    let ctrl_meta = bench::derive_case_meta(Some("frost-stored"), "btree.4096.extend_interleaved");
    assert_eq!(frost_meta.op, "extend_interleaved");
    assert_eq!(ctrl_meta.op, "extend_interleaved");
    assert_eq!(frost_meta.size, Some(4_096));
    assert_eq!(ctrl_meta.size, Some(4_096));
    assert!(filter.matches(&frost_meta));
    assert!(filter.matches(&ctrl_meta));

    let json = bench::format_case_meta_json(&frost_meta);
    assert!(json.contains("\"op\":\"extend_interleaved\""));
    assert!(json.contains("\"size\":4096"));
    assert!(json.contains("\"role\":\"frost\""));
}
