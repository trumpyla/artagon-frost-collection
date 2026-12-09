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
printf '{"threads":[{"name":"main","samples":{"length":12,"time":[1,2,3]}}]}\n' | gzip -c >"$4"
printf 'case,median_ns\nordered.balanced_65536.frost_count,12345\n'
STUB
  chmod +x ./cargo-stub ./rustc-stub ./samply-stub
  BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub FROST_BENCH_LIST=1 \
    FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  local files=(target/bench-profiles/sets.*/bench.csv)
  local obs_files=(target/bench-profiles/sets.*/observation.json)
  grep -q 'ordered.balanced_65536.frost_count,12345' "${files[0]}"
  jq -e '
    .schema == "frost-bench-profile-observation/v1" and
    .kind == "bench_profile" and
    .status == "measured" and
    .bench_target == "sets" and
    .thread_count == 1 and
    .sample_total == 12 and
    (.archive_bytes > 0) and
    (.archive_sha256 | length == 64) and
    .case_names == ["ordered.balanced_65536.frost_count"] and
    .raw_profile_policy == "private_scratch_do_not_publish"
  ' "${obs_files[0]}"
  # Verify sanitized receipt omits absolute fixture path, HOME, and USER.
  run grep -Fq "$fixture" "${obs_files[0]}"
  [ "$status" -ne 0 ]
  if [[ -n ${HOME:-} ]]; then
    run grep -Fq "$HOME" "${obs_files[0]}"
    [ "$status" -ne 0 ]
  fi
}

@test "profiler rejects corrupt gzip archive, zero thread samples, and empty benchmark CSV" {
  local fixture="$BATS_TEST_TMPDIR/bad profile project"
  mkdir -p "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts"
  cd "$fixture" || return 1
  cat >cargo-stub <<'STUB'
#!/usr/bin/env bash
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
  exit 0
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

  # Evaluate 5 paired rounds: P=100s, W=40s, M=120s, h=0.80 -> E=56s, savings=44s >= max(2, 5)=5s.
  local eval_dir="$fixture/eval-pass"
  mkdir -p "$eval_dir"
  local r=1
  for r in 1 2 3 4 5; do
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"plain",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"disabled",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:null,restored_key_exact_hit:null,save_status:null,
      job_id:"j-p",timing_resolution:"milliseconds",durations_ms:{setup:0,restore:0,build:100000,flush:0,save:0},
      process_exit_code:0,kache_events:{total:0,cold_misses:0,warm_local_hits:0},store_bytes:0,service_bytes:null
    }' >"$eval_dir/round-$r-plain.json"
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" --arg k "key-$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"cold",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"kache 2.3.1",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:$k,restored_key_exact_hit:null,save_status:"success",
      job_id:"j-c",timing_resolution:"milliseconds",durations_ms:{setup:2000,restore:0,build:105000,flush:1000,save:12000},
      process_exit_code:0,kache_events:{total:10,cold_misses:10,warm_local_hits:0},store_bytes:4096,service_bytes:2048
    }' >"$eval_dir/round-$r-cold.json"
    # shellcheck disable=SC2016
    jq -n --argjson r "$r" --arg k "key-$r" '{
      schema:"frost-kache-ci-arm/v1",arm:"warm",round:$r,workload:"canary",status:"valid",reason:null,
      source_revision:"abc",source_dirty:false,observed_at:"2026-12-09T00:00:00Z",target:"x86_64-unknown-linux-gnu",
      rustc_release:"1.99.1",cargo_version:"cargo 1.99.1",kache_version:"kache 2.3.1",lockfile_sha256:"l",
      kache_config_sha256:"c",sanitized_argv:[],cache_key:$k,restored_key_exact_hit:true,save_status:null,
      job_id:"j-w",timing_resolution:"milliseconds",durations_ms:{setup:2000,restore:8000,build:29000,flush:1000,save:0},
      process_exit_code:0,kache_events:{total:10,cold_misses:0,warm_local_hits:10},store_bytes:4096,service_bytes:null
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
    .summary.meets_rollout_threshold == true and
    .summary.recommendation == "eligible_for_ci_review"
  ' "$eval_dir/obs.json"

  # Fewer than 5 rounds fails closed.
  run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" evaluate \
    --assumed-hit-rate 0.80 --min-rounds 5 --output "$eval_dir/short.json" \
    "$eval_dir/round-1-plain.json" "$eval_dir/round-1-cold.json" "$eval_dir/round-1-warm.json"
  [ "$status" -eq 4 ]
}
