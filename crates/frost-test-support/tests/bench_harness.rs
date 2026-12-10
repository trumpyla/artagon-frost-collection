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
        .env("FROST_BENCH_SUBPROCESS_PROBE", mode);
    for &(k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn subprocess probe")
}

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
