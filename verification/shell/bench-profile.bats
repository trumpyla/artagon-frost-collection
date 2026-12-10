#!/usr/bin/env bats
# Target: scripts/bench-profile.sh and scripts/kache-ci-experiment.sh under
# Bash 3.2+ with jq and gzip. Cargo, samply, and kache are replaced by inert
# stubs; no live profiling or network transfer occurs here.

@test "profiler selects the unique bench executable, validates gzipped profile JSON, and writes a sanitized v1 receipt" {
  local fixture="$BATS_TEST_TMPDIR/profiling project"
  mkdir -p "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts"
  cd "$fixture" || return 1
  cat >cargo-stub <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == metadata ]]; then
  printf '{"workspace_members":["pkg-s"],"packages":[{"id":"pkg-s","name":"frost-stored","targets":[{"name":"sets","kind":["bench"]}]}]}\n'
  exit 0
fi
for arg in "$@"; do
  if [[ $arg == --workspace ]]; then
    printf 'error: bench-profile must not build --workspace\n' >&2
    exit 99
  fi
done
[[ $* == *'-p frost-stored --bench sets'* ]]
printf '%s\n' \
  '{"reason":"compiler-artifact","target":{"kind":["lib"],"name":"sets"},"executable":null}' \
  '{"reason":"compiler-artifact","target":{"kind":["bench"],"name":"sets"},"executable":"/some place/sets"}'
STUB
  cat >rustc-stub <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: aarch64-apple-darwin\n'
STUB
  cat >samply-stub <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
  printf 'samply 0.13.1\n'
  exit 0
fi
[[ $# == 6 && $1 == record && $2 == --save-only && $3 == -o && $5 == -- && $6 == "/some place/sets" ]]
[[ -z ${FROST_BENCH_LIST+x} ]]
[[ -z ${FROST_BENCH_QUICK+x} ]]
[[ ${FROST_BENCH_PKG:-} == frost-stored ]]
[[ ${FROST_BENCH_FILTER:-} == only_one ]]
[[ ${FROST_BENCH_TAGS:-} == 'family=ordered;role=frost' ]]
printf '{"threads":[{"name":"main","stringArray":["frost::lookup","/Users/alice/secret/hot_fn"],"funcTable":{"name":[0,1]},"frameTable":{"func":[0,1]},"stackTable":{"frame":[0,1]},"samples":{"length":12,"stack":[0,0,0,1],"time":[1,2,3]}}]}\n' | gzip -c >"$4"
printf 'case,median_ns\nordered.balanced_65536.frost_count,12345\n'
STUB
  chmod +x ./cargo-stub ./rustc-stub ./samply-stub
  BENCH=sets BENCH_FILTER=only_one FROST_BENCH_TAGS='family=ordered;role=frost' \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_BENCH_LIST=1 FROST_BENCH_QUICK=1 \
    FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  local files=(target/bench-profiles/sets.*/bench.csv)
  local obs_files=(target/bench-profiles/sets.*/observation.json)
  local sym_files=(target/bench-profiles/sets.*/top-symbols.tsv)
  grep -q 'ordered.balanced_65536.frost_count,12345' "${files[0]}"
  jq -e '
    .schema == "frost-bench-profile-observation/v1" and
    .kind == "bench_profile" and
    .status == "measured" and
    .effective_mode == "filtered" and
    .bench_pkg == "frost-stored" and
    .bench_target == "sets" and
    .selectors.BENCH_FILTER == "only_one" and
    .selectors.FROST_BENCH_TAGS == "family=ordered;role=frost" and
    .thread_count == 1 and
    .sample_total == 12 and
    (.archive_bytes > 0) and
    (.archive_sha256 | length == 64) and
    .case_names == ["ordered.balanced_65536.frost_count"] and
    (.top_symbols | length == 2) and
    (.top_symbols[0].symbol == "frost::lookup") and
    (.top_symbols[1].symbol == "<user_path>/secret/hot_fn") and
    .raw_profile_policy == "private_scratch_do_not_publish"
  ' "${obs_files[0]}"
  grep -Fq 'frost::lookup' "${sym_files[0]}"
  run grep -Fq '/Users/alice' "${sym_files[0]}"
  [ "$status" -ne 0 ]
  # Verify sanitized receipt omits absolute fixture path, HOME, and USER.
  run grep -Fq "$fixture" "${obs_files[0]}"
  [ "$status" -ne 0 ]
  if [[ -n ${HOME:-} ]]; then
    run grep -Fq "$HOME" "${obs_files[0]}"
    [ "$status" -ne 0 ]
  fi

  # Mismatched selectors and invalid tag syntax fail closed with exit 2 before Cargo.
  BENCH=sets BENCH_PKG=frost-stored BENCH_FILTER=a FROST_BENCH_FILTER=b \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'disagrees with FROST_BENCH_FILTER'* ]]

  BENCH=sets BENCH_PKG=frost-stored FROST_BENCH_TAGS='unknown_key=foo' \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'unknown tag key'* ]]
}

@test "profiler rejects corrupt gzip archive, zero thread samples, and empty benchmark CSV" {
  local fixture="$BATS_TEST_TMPDIR/bad profile project"
  mkdir -p "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts"
  cd "$fixture" || return 1
  cat >cargo-stub <<'STUB'
#!/usr/bin/env bash
if [[ ${1:-} == metadata ]]; then
  printf '{"workspace_members":["pkg-s"],"packages":[{"id":"pkg-s","name":"frost-stored","targets":[{"name":"sets","kind":["bench"]}]}]}\n'
  exit 0
fi
printf '%s\n' '{"reason":"compiler-artifact","target":{"kind":["bench"],"name":"sets"},"executable":"/some/sets"}'
STUB
  cat >rustc-stub <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: x86_64-unknown-linux-gnu\n'
STUB
  cat >samply-stub <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
  printf 'samply 0.13.1\n'
  exit 0
fi
case ${STUB_MODE:-corrupt} in
  corrupt)
    printf 'not gzip bytes\n' >"$4"
    printf 'case,median_ns\na,1\n'
    ;;
  zero_samples)
    printf '{"threads":[{"name":"main","samples":{"length":0,"time":[]}}]}\n' | gzip -c >"$4"
    printf 'case,median_ns\na,1\n'
    ;;
  empty_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    ;;
  header_only_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
    ;;
  malformed_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf 'case,median_ns\nbroken_row,not_a_number\n'
    ;;
  headerless_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf 'compile-count,123\n'
    ;;
  width_mismatch_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
    printf 'short_row,123\n'
    ;;
esac
STUB
  chmod +x ./cargo-stub ./rustc-stub ./samply-stub

  STUB_MODE=corrupt BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'invalid_gzip_archive'* ]]

  STUB_MODE=zero_samples BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'zero_profile_samples'* ]]

  STUB_MODE=empty_csv BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'empty CSV'* ]]

  # W1-M23: Header-only CSV with valid sampled archive must fail as invalid (never measured).
  rm -rf target/bench-profiles
  STUB_MODE=header_only_csv BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'zero_timed_csv_rows'* ]]
  local obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "zero_timed_csv_rows" and .case_names == [] and .effective_mode == "full"' "${obs[0]}"

  # Malformed numeric CSV row fails closed.
  rm -rf target/bench-profiles
  STUB_MODE=malformed_csv BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'malformed_bench_csv'* ]]

  # Headerless numeric diagnostic text cannot pass as timed CSV rows.
  rm -rf target/bench-profiles
  STUB_MODE=headerless_csv BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing_or_unrecognized_bench_csv_header'* ]]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "missing_or_unrecognized_bench_csv_header" and .case_names == []' "${obs[0]}"

  # Column width mismatch against the 12-column native header fails closed.
  rm -rf target/bench-profiles
  STUB_MODE=width_mismatch_csv BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'malformed_bench_csv'* ]]
}

@test "profiler --smoke records both successful and permission-denied smoke receipts" {
  local fixture="$BATS_TEST_TMPDIR/smoke project"
  mkdir -p "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts"
  cd "$fixture" || return 1
  cat >rustc-stub <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: x86_64-unknown-linux-gnu\n'
STUB
  cat >samply-stub <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
  printf 'samply 0.13.1\n'
  exit 0
fi
if [[ ${STUB_DENY:-0} == 1 ]]; then
  printf 'perf_event_paranoid denied\n' >&2
  exit 13
fi
printf '{"threads":[{"name":"smoke","samples":{"length":3}}]}\n' | gzip -c >"$4"
STUB
  chmod +x ./rustc-stub ./samply-stub

  STUB_DENY=0 SAMPLY=./samply-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh --smoke
  [ "$status" -eq 0 ]
  local obs=(target/bench-profiles/smoke.*/observation.json)
  jq -e '.kind == "permission_smoke" and .status == "measured" and .sample_total == 3' "${obs[0]}"

  rm -rf target/bench-profiles
  STUB_DENY=1 SAMPLY=./samply-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh --smoke
  [ "$status" -eq 13 ]
  obs=(target/bench-profiles/smoke.*/observation.json)
  jq -e '.kind == "permission_smoke" and .status == "failed" and .process_exit_code == 13' "${obs[0]}"
}

@test "kache-ci-experiment enforces cold misses, warm exact hits, and transfer-inclusive A/B evaluation" {
  local fixture="$BATS_TEST_TMPDIR/kache exp project"
  mkdir -p "$fixture/scripts" "$fixture/.config" "$fixture/bin"
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-ci-experiment.sh" "$fixture/scripts/"
  cp "$BATS_TEST_DIRNAME/../../.config/kache.toml" "$fixture/.config/"
  printf 'lock-bytes\n' >"$fixture/Cargo.lock"
  chmod +x "$fixture/scripts/kache-ci-experiment.sh"

  cat >"$fixture/bin/rustc" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: x86_64-unknown-linux-gnu\n'
STUB
  cat >"$fixture/bin/kache" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
  printf 'kache 2.3.1\n'
  exit 0
fi
if [[ ${1:-} == daemon && ${2:-} == stop ]]; then
  exit "${STUB_DAEMON_STOP_EXIT:-0}"
fi
exit 0
STUB
  cat >"$fixture/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ -n ${RUSTC_WRAPPER:-} ]]; then
  [[ -n ${KACHE_RUNTIME_DIR:-} && -n ${KACHE_CACHE_DIR:-} ]]
  [[ "$KACHE_RUNTIME_DIR" != "$KACHE_CACHE_DIR"* ]]
  mkdir -p "$KACHE_CACHE_DIR"
  printf 'cached-object\n' >"$KACHE_CACHE_DIR/obj.bin"
  if [[ -n ${STUB_EVENT_LINE:-} ]]; then
    printf '%s\n' "$STUB_EVENT_LINE" >>"$KACHE_RUNTIME_DIR/events.jsonl"
  fi
fi
STUB
  chmod +x "$fixture/bin/rustc" "$fixture/bin/kache" "$fixture/bin/cargo"

  # Deterministic unique cache key.
  FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    cache-key --workload canary --round 1 --run-id 42 --attempt 1
  [ "$status" -eq 0 ]
  [[ "$output" == frost-kache-exp-v1-*x86_64-unknown-linux-gnu-1.99.1-kache-2.3.1-*canary-run42-att1-r1 ]]

  # Cold arm rejects zero misses.
  STUB_EVENT_LINE='{"result":"local_hit"}' \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm cold --round 1 --workload canary --store-dir "$fixture/s1" --cache-key k1 \
    --output "$fixture/cold-zero.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "zero_cold_misses"' "$fixture/cold-zero.json"

  # Warm arm rejects missing cache restore hit.
  STUB_EVENT_LINE='{"result":"local_hit"}' \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm warm --round 1 --workload canary --store-dir "$fixture/s1" --cache-key k1 \
    --cache-hit false --output "$fixture/warm-miss.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "cache_restore_miss"' "$fixture/warm-miss.json"

  # Warm arm rejects zero local hits even when restore hit=true.
  STUB_EVENT_LINE='{"result":"miss"}' \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm warm --round 1 --workload canary --store-dir "$fixture/s1" --cache-key k1 \
    --cache-hit true --output "$fixture/warm-no-hit.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "zero_warm_local_hits"' "$fixture/warm-no-hit.json"

  # W1-H3: host-ci workload must abort on failing first command (`make check`) instead of swallowing it.
  local make_log="$fixture/make-calls.log"
  cat >"$fixture/bin/make" <<'STUB'
#!/usr/bin/env bash
set -eu
printf '%s\n' "$1" >>"$STUB_MAKE_LOG"
if [[ $1 == check ]]; then
  exit 17
fi
exit 0
STUB
  chmod +x "$fixture/bin/make"
  STUB_MAKE_LOG="$make_log" FROST_REPO_ROOT="$fixture" MAKE="$fixture/bin/make" \
    CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm plain --round 1 --workload host-ci --output "$fixture/host-ci-fail.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "workload_command_failed" and .process_exit_code == 17' "$fixture/host-ci-fail.json"
  [ "$(<"$make_log")" = 'check' ]

  # W1-M28: Failed kache daemon stop must invalidate the arm instead of being swallowed.
  STUB_EVENT_LINE='{"result":"miss"}' STUB_DAEMON_STOP_EXIT=9 \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm cold --round 1 --workload canary --store-dir "$fixture/s-flush" --cache-key k-flush \
    --miss-lookup-ms 500 --miss-lookup-status measured --output "$fixture/cold-flush-fail.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "daemon_flush_failed" and .flush_status == "failed" and .flush_exit_code == 9' \
    "$fixture/cold-flush-fail.json"

  # W1-M28: finalize-cold emits null + service_bytes_status=unavailable when API lookup fails/missing.
  STUB_EVENT_LINE='{"result":"miss"}' \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm cold --round 1 --workload canary --store-dir "$fixture/s-ok" --cache-key k-ok \
    --miss-lookup-ms 500 --miss-lookup-status measured --output "$fixture/cold-pre.json"
  [ "$status" -eq 0 ]
  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" finalize-cold \
    --input "$fixture/cold-pre.json" --output "$fixture/cold-unavail.json" \
    --save-ms 1200 --save-status success --service-bytes null --service-bytes-status unavailable
  [ "$status" -eq 0 ]
  jq -e '.service_bytes == null and .service_bytes_status == "unavailable" and .cache_event_status.service_lookup == "unavailable"' \
    "$fixture/cold-unavail.json"

  # Evaluate 5 paired rounds: P=100s, W=40s, M=(2+5+100+1+12)=120s (incl. 5s miss_lookup), h=0.80 -> E=56s, savings=44s >= max(2, 5)=5s.
  local eval_dir="$fixture/eval-pass"
  mkdir -p "$eval_dir"
  local r=1
  for r in 1 2 3 4 5; do
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"plain",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"disabled",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:null,restored_key_exact_hit:null,miss_lookup_status:null,
      flush_status:null,save_status:null,job_id:"j-p",timing_resolution:"milliseconds",
      durations_ms:{setup:0,restore:0,miss_lookup:0,build:100000,flush:0,save:0},
      process_exit_code:0,kache_events:{total:0,cold_misses:0,warm_local_hits:0},store_bytes:0,service_bytes:null,service_bytes_status:null
    }' >"$eval_dir/round-$r-plain.json"
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" --arg k "key-$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"cold",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"kache 2.3.1",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:$k,restored_key_exact_hit:null,miss_lookup_status:"measured",
      flush_status:"success",save_status:"success",job_id:"j-c",timing_resolution:"milliseconds",
      durations_ms:{setup:2000,restore:0,miss_lookup:5000,build:100000,flush:1000,save:12000},
      process_exit_code:0,kache_events:{total:10,cold_misses:10,warm_local_hits:0},store_bytes:4096,service_bytes:2048,service_bytes_status:"measured"
    }' >"$eval_dir/round-$r-cold.json"
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" --arg k "key-$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"warm",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"kache 2.3.1",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:$k,restored_key_exact_hit:true,miss_lookup_status:null,
      flush_status:"success",save_status:null,job_id:"j-w",timing_resolution:"milliseconds",
      durations_ms:{setup:2000,restore:8000,miss_lookup:0,build:29000,flush:1000,save:0},
      process_exit_code:0,kache_events:{total:10,cold_misses:0,warm_local_hits:10},store_bytes:4096,service_bytes:null,service_bytes_status:null
    }' >"$eval_dir/round-$r-warm.json"
  done

  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" evaluate \
    --assumed-hit-rate 0.80 --min-rounds 5 --output "$eval_dir/obs.json" "$eval_dir"/round-*.json
  [ "$status" -eq 0 ]
  jq -e '
    .schema == "frost-kache-ci-observation/v1" and
    .ci_yml_untouched == true and
    .summary.median_plain_secs == 100 and
    .summary.median_warm_total_secs == 40 and
    .summary.median_miss_total_secs == 120 and
    ((.summary.median_expected_cached_secs - 56) | fabs < 1e-9) and
    ((.summary.median_net_savings_secs - 44) | fabs < 1e-9) and
    .decision_rule.break_even_hit_rate == 0.25 and
    .summary.transfer_evidence_complete == true and
    .summary.promotion_blockers == [] and
    .summary.meets_rollout_threshold == true and
    .summary.recommendation == "eligible_for_ci_review" and
    .paired_rounds[0].miss_lookup_secs == 5
  ' "$eval_dir/obs.json"

  # W1-M28: Unavailable service_bytes blocks promotion even when timings beat threshold.
  local eval_unavail="$fixture/eval-unavail"
  cp -R "$eval_dir" "$eval_unavail"
  jq '.service_bytes = null | .service_bytes_status = "unavailable"' \
    "$eval_unavail/round-1-cold.json" >"$eval_unavail/round-1-cold.json.tmp"
  mv "$eval_unavail/round-1-cold.json.tmp" "$eval_unavail/round-1-cold.json"
  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" evaluate \
    --assumed-hit-rate 0.80 --min-rounds 5 --output "$eval_unavail/obs.json" "$eval_unavail"/round-*.json
  [ "$status" -eq 0 ]
  jq -e '
    .summary.transfer_evidence_complete == false and
    .summary.meets_rollout_threshold == false and
    .summary.recommendation == "do_not_enable_ci" and
    (.summary.promotion_blockers | index("unavailable_service_bytes") != null)
  ' "$eval_unavail/obs.json"

  # W1-M28: Unmeasured cold miss-lookup also blocks promotion.
  local eval_no_lookup="$fixture/eval-no-lookup"
  cp -R "$eval_dir" "$eval_no_lookup"
  jq '.miss_lookup_status = "not_measured"' \
    "$eval_no_lookup/round-1-cold.json" >"$eval_no_lookup/round-1-cold.json.tmp"
  mv "$eval_no_lookup/round-1-cold.json.tmp" "$eval_no_lookup/round-1-cold.json"
  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" evaluate \
    --assumed-hit-rate 0.80 --min-rounds 5 --output "$eval_no_lookup/obs.json" "$eval_no_lookup"/round-*.json
  [ "$status" -eq 0 ]
  jq -e '
    .summary.transfer_evidence_complete == false and
    .summary.meets_rollout_threshold == false and
    .summary.recommendation == "do_not_enable_ci" and
    (.summary.promotion_blockers | index("unmeasured_miss_lookup") != null)
  ' "$eval_no_lookup/obs.json"

  # Fewer than 5 rounds fails closed.
  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" evaluate \
    --assumed-hit-rate 0.80 --min-rounds 5 --output "$eval_dir/short.json" \
    "$eval_dir/round-1-plain.json" "$eval_dir/round-1-cold.json" "$eval_dir/round-1-warm.json"
  [ "$status" -eq 4 ]
}

@test "bench-baab evaluates multi-case guardrail rows without jq string iteration errors and reverts on guardrail breach" {
  local baab_script="$BATS_TEST_DIRNAME/../../scripts/bench-baab.sh"
  local work="$BATS_TEST_TMPDIR/baab-guardrails"
  mkdir -p "$work"
  local lock_dir="$work/baab.lock"

  cat >"$work/before_multi" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
printf 'normal.ordered_map.n4096.frost.build,100,4000.0,3990.0,4010.0,3990,3995,4000,4000,4005,4008,4010\n'
STUB

  cat >"$work/after_guard_ok" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,501.0,498.0,504.0,498,499,501,501,502,503,504\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2020.0,2010.0,2030.0,2010,2015,2020,2020,2025,2028,2030\n'
printf 'normal.ordered_map.n4096.frost.build,100,3960.0,3950.0,3970.0,3950,3955,3960,3960,3965,3968,3970\n'
STUB

  cat >"$work/after_guard_breach" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,501.0,498.0,504.0,498,499,501,501,502,503,504\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2160.0,2150.0,2170.0,2150,2155,2160,2160,2165,2168,2170\n'
printf 'normal.ordered_map.n4096.frost.build,100,3980.0,3970.0,3990.0,3970,3975,3980,3980,3985,3988,3990\n'
STUB
  chmod +x "$work/before_multi" "$work/after_guard_ok" "$work/after_guard_breach"

  # Multi-case run with guardrails within tolerance (+1.0% <= 3.0%) -> KEEP and reports worst guardrail.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-ok" --tsv "$work/multi.tsv" \
    --iter 1 --hyp-id H-N3a --bead-id frost-9fn.2
  [ "$status" -eq 0 ]
  jq -e '
    .decision == "KEEP" and
    .guardrail_breach == false and
    .worst_guardrail.case_name == "normal.ordered_map.n4096.frost.iter" and
    .worst_guardrail.delta_pct == 1.0
  ' "$work/out-ok/baab-summary.json"
  grep -Fq 'normal.ordered_map.n4096.frost.iter:+1%' "$work/multi.tsv"

  # Multi-case run where guardrail regresses (+8.0% > 3.0% in both pairs) -> REVERT.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_breach" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-breach" --tsv "$work/multi.tsv" \
    --iter 2 --hyp-id H-N3b --bead-id frost-9fn.2
  [ "$status" -eq 0 ]
  jq -e '
    .decision == "REVERT" and
    .guardrail_breach == true and
    .worst_guardrail.case_name == "normal.ordered_map.n4096.frost.iter" and
    .worst_guardrail.delta_pct == 8.0
  ' "$work/out-breach/baab-summary.json"
  grep -Fq 'normal.ordered_map.n4096.frost.iter:+8%' "$work/multi.tsv"
}
