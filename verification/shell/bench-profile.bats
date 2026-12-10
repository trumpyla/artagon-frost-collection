#!/usr/bin/env bats
# Target: scripts/bench-profile.sh, scripts/bench-baab.sh, and scripts/kache-ci-experiment.sh
# under Bash 3.2+ with jq and gzip. Cargo, samply, and kache are replaced by inert
# stubs; no live profiling or network transfer occurs here.

@test "profiler selects the unique bench executable, validates inventory membership and gzipped profile JSON, and writes a sanitized v1 receipt" {
  local fixture="$BATS_TEST_TMPDIR/profiling project"
  local lock_path="$BATS_TEST_TMPDIR/profile-main.lock.d"
  mkdir -p "$fixture/scripts" "$fixture/crates/frost-stored/verification/metadata"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts/"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh" "$fixture/scripts/"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-selector.sh" "$fixture/scripts/"
  chmod +x "$fixture/scripts/bench-profile.sh" "$fixture/scripts/bench-lock.sh" "$fixture/scripts/bench-selector.sh"
  cd "$fixture" || return 1

  cat >"$fixture/crates/frost-stored/verification/metadata/bench-inventory.json" <<'JSON'
{
  "schema": "frost-bench-inventory/1",
  "targets": {
    "benches/sets.rs": [
      {"name": "ordered.balanced_65536.frost_count", "timing": "operation"},
      {"name": "ordered.balanced_65536.std_count", "timing": "operation"},
      {"name": "scaling.ordered.n1000.frost_count", "timing": "operation"}
    ]
  }
}
JSON
  cat >"$fixture/crates/frost-stored/verification/metadata/bench-tags.json" <<'JSON'
{
  "schema": "frost-bench-tags/1",
  "package": "frost-stored",
  "targets": {
    "benches/sets.rs": [
      {"name":"ordered.balanced_65536.frost_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"frost","hit_rate":null,"tier":"default","tags":["default","frost","ordered"]},
      {"name":"ordered.balanced_65536.std_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"control","hit_rate":null,"tier":"default","tags":["control","default","ordered"]},
      {"name":"scaling.ordered.n1000.frost_count","family":"ordered","crate":"frost-stored","op":"count","size":1000,"role":"frost","hit_rate":null,"tier":"scaling","tags":["frost","ordered","scaling"]}
    ]
  }
}
JSON

  local cargo_log="$BATS_TEST_TMPDIR/profile-cargo.log"
  cat >cargo-stub <<STUB
#!/usr/bin/env bash
set -eu
printf 'CARGO %s\n' "\$*" >>"$cargo_log"
if [[ \${1:-} == metadata ]]; then
  printf '{"workspace_members":["pkg-s"],"packages":[{"id":"pkg-s","name":"frost-stored","manifest_path":"%s/crates/frost-stored/Cargo.toml","targets":[{"name":"sets","kind":["bench"],"src_path":"%s/crates/frost-stored/benches/sets.rs"}]}]}\n' "$fixture" "$fixture"
  exit 0
fi
for arg in "\$@"; do
  if [[ \$arg == --workspace ]]; then
    printf 'error: bench-profile must not build --workspace\n' >&2
    exit 99
  fi
done
[[ \$* == *'-p frost-stored --bench sets'* ]]
printf '%s\n' \
  '{"reason":"compiler-artifact","target":{"kind":["lib"],"name":"sets"},"executable":null}' \
  '{"reason":"compiler-artifact","target":{"kind":["bench"],"name":"sets"},"executable":"/some place/sets"}'
STUB
  cat >rustc-stub <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1 (abc1234 2026-10-13)\nrelease: 1.99.1\nhost: aarch64-apple-darwin\n'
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
[[ ${FROST_BENCH_FILTER:-} == balanced_65536 ]]
[[ ${FROST_BENCH_TAGS:-} == 'family=ordered;role=frost' ]]
printf '{"threads":[{"name":"main","stringArray":["frost::lookup","/Users/alice/secret/hot_fn","build-box.corp.local","550e8400-e29b-41d4-a716-446655440000","/opt/private/lib/foo"],"funcTable":{"name":[0,1,2,3,4]},"frameTable":{"func":[0,1,2,3,4]},"stackTable":{"frame":[0,1,2,3,4]},"samples":{"length":12,"stack":[0,0,0,1,2,3,4],"time":[1,2,3,4,5,6,7]}}]}\n' | gzip -c >"$4"
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'ordered.balanced_65536.frost_count,100,12345.0,12000.0,12500.0,12000,12100,12200,12345,12400,12450,12500\n'
STUB
  chmod +x ./cargo-stub ./rustc-stub ./samply-stub

  FROST_BENCH_LOCK_PATH="$lock_path" \
    BENCH=sets BENCH_FILTER=balanced_65536 FROST_BENCH_TAGS='family=ordered;role=frost' \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_BENCH_LIST=1 FROST_BENCH_QUICK=1 \
    FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  local files=(target/bench-profiles/sets.*/bench.csv)
  local obs_files=(target/bench-profiles/sets.*/observation.json)
  local sym_files=(target/bench-profiles/sets.*/top-symbols.tsv)
  grep -q 'ordered.balanced_65536.frost_count,100,12345.0' "${files[0]}"
  jq -e '
    .schema == "frost-bench-profile-observation/v1" and
    .kind == "bench_profile" and
    .status == "measured" and
    .effective_mode == "filtered" and
    .bench_pkg == "frost-stored" and
    .bench_target == "sets" and
    .selectors.BENCH_FILTER == "balanced_65536" and
    .selectors.FROST_BENCH_TAGS == "family=ordered;role=frost" and
    .thread_count == 1 and
    .sample_total == 12 and
    (.archive_bytes > 0) and
    (.archive_sha256 | length == 64) and
    .case_names == ["ordered.balanced_65536.frost_count"] and
    (.top_symbols | length == 2) and
    (.top_symbols | map(.symbol) | sort == ["<redacted>", "frost::lookup"]) and
    .raw_profile_policy == "private_scratch_do_not_publish"
  ' "${obs_files[0]}"
  grep -Fq 'frost::lookup' "${sym_files[0]}"
  # Verify private path suffixes, hostnames, UUIDs, fixture path, and HOME are completely absent.
  local leak
  for leak in '/Users/alice' 'secret' 'hot_fn' 'build-box' '550e8400' '/opt/private' "$fixture"; do
    run grep -Fq "$leak" "${sym_files[0]}"
    [ "$status" -ne 0 ]
    run grep -Fq "$leak" "${obs_files[0]}"
    [ "$status" -ne 0 ]
  done
  if [[ -n ${HOME:-} ]]; then
    run grep -Fq "$HOME" "${obs_files[0]}"
    [ "$status" -ne 0 ]
  fi

  # Invalid selectors, interior empty '+' alternatives, CRLF, and oversized u64 sizes fail exit 2 before Cargo.
  rm -f "$cargo_log"
  FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets BENCH_PKG=frost-stored BENCH_FILTER=a FROST_BENCH_FILTER=b \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'disagrees with FROST_BENCH_FILTER'* ]]
  [ ! -e "$cargo_log" ]

  local bad_tag
  for bad_tag in 'unknown_key=foo' 'role=frost+;family=ordered' 'role=frost++control' 'size=18446744073709551616' 'size=99999999999999999999999' $'role=frost\r'; do
    rm -f "$cargo_log"
    FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets BENCH_PKG=frost-stored FROST_BENCH_TAGS="$bad_tag" \
      SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
      run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
    [ "$status" -eq 2 ]
    [ ! -e "$cargo_log" ]
  done

  # Zero-match selector fails exit 2 before Cargo bench --no-run.
  rm -f "$cargo_log"
  FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets BENCH_PKG=frost-stored BENCH_FILTER=no_such_case \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'matched zero expected benchmark cases'* ]]
  run grep -Fq 'bench --locked' "$cargo_log"
  [ "$status" -ne 0 ]

  # Active tag filter with missing bench-tags.json sidecar fails exit 2 before Cargo bench --no-run.
  mv "$fixture/crates/frost-stored/verification/metadata/bench-tags.json" "$fixture/bench-tags.bak"
  rm -f "$cargo_log"
  FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets BENCH_PKG=frost-stored FROST_BENCH_TAGS='role=frost' \
    SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'missing bench-tags.json sidecar'* ]]
  run grep -Fq 'bench --locked' "$cargo_log"
  [ "$status" -ne 0 ]
}

@test "profiler rejects corrupt archives, CSV membership mismatches, extractor errors, missing samply, and respects shared host lock" {
  local fixture="$BATS_TEST_TMPDIR/bad profile project"
  local lock_path="$BATS_TEST_TMPDIR/profile-bad.lock.d"
  mkdir -p "$fixture/scripts" "$fixture/crates/frost-stored/verification/metadata"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts/"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh" "$fixture/scripts/"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-selector.sh" "$fixture/scripts/"
  chmod +x "$fixture/scripts/bench-profile.sh" "$fixture/scripts/bench-lock.sh" "$fixture/scripts/bench-selector.sh"
  cd "$fixture" || return 1

  cat >"$fixture/crates/frost-stored/verification/metadata/bench-inventory.json" <<'JSON'
{
  "schema": "frost-bench-inventory/1",
  "targets": {
    "benches/sets.rs": [
      {"name": "ordered.balanced_65536.frost_count", "timing": "operation"},
      {"name": "ordered.balanced_65536.std_count", "timing": "operation"}
    ]
  }
}
JSON
  cat >"$fixture/crates/frost-stored/verification/metadata/bench-tags.json" <<'JSON'
{
  "schema": "frost-bench-tags/1",
  "package": "frost-stored",
  "targets": {
    "benches/sets.rs": [
      {"name":"ordered.balanced_65536.frost_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"frost","hit_rate":null,"tier":"default","tags":["default","frost","ordered"]},
      {"name":"ordered.balanced_65536.std_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"control","hit_rate":null,"tier":"default","tags":["control","default","ordered"]}
    ]
  }
}
JSON

  cat >cargo-stub <<STUB
#!/usr/bin/env bash
if [[ \${1:-} == metadata ]]; then
  printf '{"workspace_members":["pkg-s"],"packages":[{"id":"pkg-s","name":"frost-stored","manifest_path":"%s/crates/frost-stored/Cargo.toml","targets":[{"name":"sets","kind":["bench"],"src_path":"%s/crates/frost-stored/benches/sets.rs"}]}]}\n' "$fixture" "$fixture"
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
hdr='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'
row1='ordered.balanced_65536.frost_count,100,100.0,95.0,105.0,95,97,99,100,101,103,105'
row2='ordered.balanced_65536.std_count,100,200.0,195.0,205.0,195,197,199,200,201,203,205'
case ${STUB_MODE:-corrupt} in
  corrupt)
    printf 'not gzip bytes\n' >"$4"
    printf '%s\n%s\n%s\n' "$hdr" "$row1" "$row2"
    ;;
  zero_samples)
    printf '{"threads":[{"name":"main","samples":{"length":0,"time":[]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n%s\n' "$hdr" "$row1" "$row2"
    ;;
  empty_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    ;;
  header_only_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf '%s\n' "$hdr"
    ;;
  malformed_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf '%s\nordered.balanced_65536.frost_count,100,not_a_number,1,1,1,1,1,1,1,1,1\n' "$hdr"
    ;;
  headerless_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf 'compile-count,123\n'
    ;;
  width_mismatch_csv)
    printf '{"threads":[{"name":"main","samples":{"length":5}}]}\n' | gzip -c >"$4"
    printf '%s\nshort_row,123\n' "$hdr"
    ;;
  unexpected_row)
    printf '{"threads":[{"name":"main","stringArray":["frost::lookup"],"funcTable":{"name":[0]},"frameTable":{"func":[0]},"stackTable":{"frame":[0]},"samples":{"length":5,"stack":[0],"time":[1]}}]}\n' | gzip -c >"$4"
    printf '%s\nunrelated.case.name,100,100.0,95.0,105.0,95,97,99,100,101,103,105\n' "$hdr"
    ;;
  missing_row)
    printf '{"threads":[{"name":"main","stringArray":["frost::lookup"],"funcTable":{"name":[0]},"frameTable":{"func":[0]},"stackTable":{"frame":[0]},"samples":{"length":5,"stack":[0],"time":[1]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n' "$hdr" "$row1"
    ;;
  duplicate_row)
    printf '{"threads":[{"name":"main","stringArray":["frost::lookup"],"funcTable":{"name":[0]},"frameTable":{"func":[0]},"stackTable":{"frame":[0]},"samples":{"length":5,"stack":[0],"time":[1]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n%s\n%s\n' "$hdr" "$row1" "$row1" "$row2"
    ;;
  unsymbolicated)
    printf '{"threads":[{"name":"main","samples":{"length":5,"time":[1,2,3,4,5]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n%s\n' "$hdr" "$row1" "$row2"
    ;;
  redacted_only)
    printf '{"threads":[{"name":"main","stringArray":["/Users/alice/private/path.rs","unknown"],"funcTable":{"name":[0,1]},"frameTable":{"func":[0,1]},"stackTable":{"frame":[0,1]},"samples":{"length":5,"stack":[0,0,0,1,1],"time":[1,2,3,4,5]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n%s\n' "$hdr" "$row1" "$row2"
    ;;
  bad_symtab_schema)
    printf '{"threads":[{"name":"main","stringArray":42,"samples":{"length":5,"time":[1,2,3,4,5]}}]}\n' | gzip -c >"$4"
    printf '%s\n%s\n%s\n' "$hdr" "$row1" "$row2"
    ;;
esac
STUB
  chmod +x ./cargo-stub ./rustc-stub ./samply-stub

  STUB_MODE=corrupt FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'invalid_gzip_archive'* ]]

  STUB_MODE=zero_samples FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'zero_profile_samples'* ]]

  STUB_MODE=empty_csv FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'empty CSV'* ]]

  rm -rf target/bench-profiles
  STUB_MODE=header_only_csv FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'zero_timed_csv_rows'* ]]
  local obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "zero_timed_csv_rows" and .case_names == [] and .effective_mode == "full"' "${obs[0]}"

  rm -rf target/bench-profiles
  STUB_MODE=malformed_csv FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'malformed_bench_csv'* ]]

  rm -rf target/bench-profiles
  STUB_MODE=headerless_csv FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing_or_unrecognized_bench_csv_header'* ]]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "missing_or_unrecognized_bench_csv_header" and .case_names == []' "${obs[0]}"

  rm -rf target/bench-profiles
  STUB_MODE=width_mismatch_csv FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'malformed_bench_csv'* ]]

  # Unexpected row outside requested case selection fails closed and never leaks raw case names.
  rm -rf target/bench-profiles
  STUB_MODE=unexpected_row FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpected_bench_csv_case'* ]]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "unexpected_bench_csv_case" and .case_names == []' "${obs[0]}"

  # Missing expected row fails closed.
  rm -rf target/bench-profiles
  STUB_MODE=missing_row FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing_expected_bench_csv_case'* ]]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "missing_expected_bench_csv_case" and .case_names == []' "${obs[0]}"

  # Duplicate CSV row fails closed.
  rm -rf target/bench-profiles
  STUB_MODE=duplicate_row FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -ne 0 ]
  [[ "$output" == *'duplicate_bench_csv_rows'* ]]

  # Archive with positive samples but zero resolved symbols emits explicit unsymbolicated status (never measured).
  rm -rf target/bench-profiles
  STUB_MODE=unsymbolicated FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "unsymbolicated" and .reason == "no_resolved_symbols" and .sample_total == 5' "${obs[0]}"

  # Archive containing ONLY redacted and unresolved leaves MUST report unsymbolicated (not measured) while keeping buckets.
  rm -rf target/bench-profiles
  STUB_MODE=redacted_only FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '
    .status == "unsymbolicated" and
    .reason == "no_resolved_symbols" and
    any(.top_symbols[]; .symbol == "<redacted>" and .samples == 3) and
    any(.top_symbols[]; .symbol == "<unresolved>" and .samples == 2)
  ' "${obs[0]}"

  # Whitespace-padded FROST_BENCH_LLC_BYTES="  65536  " is accepted cleanly (matching Rust trim() grammar).
  cp "$fixture/crates/frost-stored/verification/metadata/bench-tags.json" "$fixture/bench-tags.orig.json"
  cat >"$fixture/crates/frost-stored/verification/metadata/bench-tags.json" <<'JSON'
{"schema":"frost-bench-tags/1","package":"frost-stored","targets":{"benches/sets.rs":[
  {"name":"ordered.balanced_65536.frost_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"frost","hit_rate":null,"tier":"default","tags":["default","frost","ordered"]},
  {"name":"ordered.balanced_65536.std_count","family":"ordered","crate":"frost-stored","op":"count","size":65536,"role":"control","hit_rate":null,"tier":"default","tags":["control","default","ordered"]},
  {"name":"ordered.balanced_65536.cold_get","family":"ordered","crate":"frost-stored","op":"get","size":65536,"role":"frost","hit_rate":null,"tier":"cold","tags":["cold","frost","ordered"]}
]}}
JSON
  rm -rf target/bench-profiles
  STUB_MODE=unsymbolicated FROST_BENCH_LLC_BYTES="  +65536  " FROST_BENCH_LOCK_PATH="$lock_path" \
    BENCH=sets BENCH_TAGS="tier=cold" SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  # Cold case was admitted by preflight (so it reached samply/CSV verification rather than failing zero-match exit 2).
  [ "$status" -eq 1 ]
  [[ "$output" == *'unexpected_bench_csv_case'* || "$output" == *'missing_expected_bench_csv_case'* ]]

  # Explicit warm-or-cold tag selection (tier=default+cold) with unset LLC exits 2 before Cargo.
  rm -rf target/bench-profiles
  STUB_MODE=unsymbolicated FROST_BENCH_LLC_BYTES="" FROST_BENCH_LOCK_PATH="$lock_path" \
    BENCH=sets BENCH_TAGS="tier=default+cold" SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 2 ]
  [[ "$output" == *'FROST_BENCH_LLC_BYTES >= 65536'* ]]
  mv "$fixture/bench-tags.orig.json" "$fixture/crates/frost-stored/verification/metadata/bench-tags.json"

  # Unsupported symbol table layout propagates jq extractor failure instead of emitting measured [].
  rm -rf target/bench-profiles
  STUB_MODE=bad_symtab_schema FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 1 ]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "invalid" and .reason == "symbol_extraction_failed"' "${obs[0]}"

  # Missing samply emits structured not_available receipt while keeping exit 1.
  rm -rf target/bench-profiles
  FROST_BENCH_LOCK_PATH="$lock_path" BENCH=sets SAMPLY="$fixture/no-such-samply" CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 1 ]
  obs=(target/bench-profiles/sets.*/observation.json)
  jq -e '.status == "not_available" and .reason == "samply_not_installed" and .samply_version == "unavailable"' "${obs[0]}"

  # Shared host lock contention: profiler waits and times out (exit 3) while another holder owns lock.
  "${FROST_TEST_BASH:-bash}" "$fixture/scripts/bench-lock.sh" --lock-dir "$lock_path" -- "${FROST_TEST_BASH:-bash}" -c 'sleep 2' &
  local holder_pid=$!
  local waited=0
  while [[ ! -f $lock_path/owner && $waited -lt 20 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -f "$lock_path/owner" ]
  FROST_BENCH_LOCK_PATH="$lock_path" FROST_BENCH_LOCK_TIMEOUT=1 \
    BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub RUSTC=./rustc-stub \
    FROST_REPO_ROOT="$fixture" run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  wait "$holder_pid" || true
  [ "$status" -eq 3 ]
  [[ "$output" == *'timed out'* ]]
}

@test "profiler --smoke records successful, permission-denied, and unavailable smoke receipts" {
  local fixture="$BATS_TEST_TMPDIR/smoke project"
  mkdir -p "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-profile.sh" "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh" "$fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-selector.sh" "$fixture/scripts"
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

  rm -rf target/bench-profiles
  SAMPLY="$fixture/no-such-samply" RUSTC=./rustc-stub FROST_REPO_ROOT="$fixture" \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh --smoke
  [ "$status" -eq 1 ]
  obs=(target/bench-profiles/smoke.*/observation.json)
  jq -e '.kind == "permission_smoke" and .status == "not_available" and .reason == "samply_not_installed"' "${obs[0]}"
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

  # host-ci workload must abort on failing first command (`make check`) instead of swallowing it.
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

  # Failed kache daemon stop must invalidate the arm instead of being swallowed.
  STUB_EVENT_LINE='{"result":"miss"}' STUB_DAEMON_STOP_EXIT=9 \
    FROST_REPO_ROOT="$fixture" CARGO="$fixture/bin/cargo" RUSTC="$fixture/bin/rustc" KACHE="$fixture/bin/kache" \
    run "${FROST_TEST_BASH:-bash}" "$fixture/scripts/kache-ci-experiment.sh" \
    run-arm --arm cold --round 1 --workload canary --store-dir "$fixture/s-flush" --cache-key k-flush \
    --miss-lookup-ms 500 --miss-lookup-status measured --output "$fixture/cold-flush-fail.json"
  [ "$status" -eq 4 ]
  jq -e '.status == "invalid" and .reason == "daemon_flush_failed" and .flush_status == "failed" and .flush_exit_code == 9' \
    "$fixture/cold-flush-fail.json"

  # finalize-cold emits null + service_bytes_status=unavailable when API lookup fails/missing.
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

  # Unavailable service_bytes blocks promotion even when timings beat threshold.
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

  # Unmeasured cold miss-lookup also blocks promotion.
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

@test "bench-baab enforces per-pair control stability, frozen guardrail rosters, allocation JSON verification, and ledger value grammar" {
  local baab_script="$BATS_TEST_DIRNAME/../../scripts/bench-baab.sh"
  local work="$BATS_TEST_TMPDIR/baab-guardrails"
  mkdir -p "$work"
  local lock_dir="$work/baab.lock"
  local sha_base='1111111111111111111111111111111111111111'
  local sha_cand='2222222222222222222222222222222222222222'

  cat >"$work/before_multi" <<'STUB'
#!/usr/bin/env bash
if [[ ${FROST_BENCH_LIST:-0} == 1 ]]; then
  printf 'case\tnormal.ordered_map.n4096.frost.lookup.hit_50\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.std.lookup.hit_50\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.frost.iter\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.frost.build\tdestructive-with-setup\n'
  exit 0
fi
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.0,99.0,101.0,99,99.5,100,100,100.5,100.8,101\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
printf 'normal.ordered_map.n4096.frost.build,100,4000.0,3990.0,4010.0,3990,3995,4000,4000,4005,4008,4010\n'
STUB

  cat >"$work/after_guard_ok" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2020.0,2010.0,2030.0,2010,2015,2020,2020,2025,2028,2030\n'
printf 'normal.ordered_map.n4096.frost.build,100,3960.0,3950.0,3970.0,3950,3955,3960,3960,3965,3968,3970\n'
STUB

  cat >"$work/after_guard_breach" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2160.0,2150.0,2170.0,2150,2155,2160,2160,2165,2168,2170\n'
printf 'normal.ordered_map.n4096.frost.build,100,3980.0,3970.0,3990.0,3970,3975,3980,3980,3985,3988,3990\n'
STUB

  # Opposing pair control drift: pair 1 = 90, pair 2 = 110 -> aggregate median = 100 (0% drift) but each pair drifts 10%!
  cat >"$work/after_masked_ctrl" <<STUB
#!/usr/bin/env bash
count_file="$work/masked_ctrl_call_count"
n=0
if [[ -f \$count_file ]]; then
  n=\$(<"\$count_file")
fi
n=\$((n + 1))
printf '%d\n' "\$n" >"\$count_file"
if ((n % 2 == 1)); then
  ctrl_val='90.0'
else
  ctrl_val='110.0'
fi
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,%s,89.0,111.0,90,90,90,100,110,110,110\n' "\$ctrl_val"
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
printf 'normal.ordered_map.n4096.frost.build,100,4000.0,3990.0,4010.0,3990,3995,4000,4000,4005,4008,4010\n'
STUB

  # 2.5% control drift (exceeds 1.0% declared A/A band even though < 3.0% guardrail floor).
  cat >"$work/after_ctrl_25pct" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,102.5,101.5,103.5,101.5,102,102.5,102.5,103,103.2,103.5\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
printf 'normal.ordered_map.n4096.frost.build,100,4000.0,3990.0,4010.0,3990,3995,4000,4000,4005,4008,4010\n'
STUB

  # Drops a guardrail (normal.ordered_map.n4096.frost.iter) in candidate arm.
  cat >"$work/after_dropped_guardrail" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
printf 'normal.ordered_map.n4096.frost.build,100,3960.0,3950.0,3970.0,3950,3955,3960,3960,3965,3968,3970\n'
STUB

  # Malformed width CSV row.
  cat >"$work/after_malformed_row" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5\n'
STUB

  # Duplicate case row in CSV.
  cat >"$work/after_duplicate_row" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
STUB

  # Flat timing binary for allocation-only KEEP testing.
  cat >"$work/after_flat_timing" <<'STUB'
#!/usr/bin/env bash
if [[ ${FROST_BENCH_LIST:-0} == 1 ]]; then
  printf 'case\tnormal.ordered_map.n4096.frost.lookup.hit_50\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.std.lookup.hit_50\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.frost.iter\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.frost.build\tdestructive-with-setup\n'
  exit 0
fi
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.0,99.0,101.0,99,99.5,100,100,100.5,100.8,101\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
printf 'normal.ordered_map.n4096.frost.build,100,4000.0,3990.0,4010.0,3990,3995,4000,4000,4005,4008,4010\n'
STUB

  chmod +x "$work"/before_multi "$work"/after_*

  cat >"$work/alloc-before.json" <<'JSON'
{"suite":"allocation_accounting","cases":[{"case":"build.hash_multimap","allocs":100,"reallocs":4,"bytes":32768}]}
JSON
  cat >"$work/alloc-after.json" <<'JSON'
{"suite":"allocation_accounting","cases":[{"case":"build.hash_multimap","allocs":40,"reallocs":0,"bytes":16384}]}
JSON

  # Omitting --control-case fails closed with exit 2.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-no-ctrl"
  [ "$status" -eq 2 ]
  [[ "$output" == *'--control-case is required'* ]]

  # Multi-case run with guardrails within tolerance (+1.0% <= 3.0%) -> KEEP and emits per-pair deltas.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-ok" --tsv "$work/multi.tsv" \
    --iter 1 --hyp-id H-N3a --bead-id frost-9fn.2 --base-sha "$sha_base" --cand-sha "$sha_cand" \
    --bench-target hashed_collections
  [ "$status" -eq 0 ]
  jq -e '
    .decision == "KEEP" and
    .roster_complete == true and
    .guardrail_breach == false and
    .worst_guardrail.case_name == "normal.ordered_map.n4096.frost.iter" and
    .worst_guardrail.delta_pct == 1.0 and
    .worst_guardrail.pair_deltas_pct == [1, 1] and
    .control_stability.ok == true and
    (.control_stability.pair_drifts | length == 2) and
    (.primary_pairs | length == 2) and
    (.before_bin_sha256 | length == 64) and
    (.after_bin_sha256 | length == 64) and
    .aa_band_derivation.declared_aa_noise_pct == 2.0 and
    .aa_band_derivation.method == "manual_threshold" and
    (.rustc | length > 0) and
    .before_arm_patched == false and
    .after_arm_patched == false and
    .base_revision == "1111111111111111111111111111111111111111" and
    .candidate_revision == "2222222222222222222222222222222222222222"
  ' "$work/out-ok/baab-summary.json"
  grep -Fq 'normal.ordered_map.n4096.frost.iter:+1%' "$work/multi.tsv"
  grep -Fq 'guardrail_pairs=p1:+1%,p2:+1%' "$work/multi.tsv"

  # Multi-case run where guardrail regresses (+8.0% > 3.0% in both pairs) -> REVERT with cand_sha=none.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_breach" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-breach" --tsv "$work/multi.tsv" \
    --iter 2 --hyp-id H-N3b --bead-id frost-9fn.2 --base-sha "$sha_base" \
    --bench-target hashed_collections
  [ "$status" -eq 0 ]
  jq -e '
    .decision == "REVERT" and
    .guardrail_breach == true and
    .worst_guardrail.case_name == "normal.ordered_map.n4096.frost.iter" and
    .worst_guardrail.delta_pct == 8.0 and
    .worst_guardrail.pair_deltas_pct == [8, 8]
  ' "$work/out-breach/baab-summary.json"
  grep -Fq 'normal.ordered_map.n4096.frost.iter:+8%' "$work/multi.tsv"

  # Opposing per-pair control drift ([100,100] vs [90,110]) MUST fail control stability (BLOCKED, exit 4).
  rm -f "$work/masked_ctrl_call_count"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_masked_ctrl" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-masked-ctrl"
  [ "$status" -eq 4 ]
  jq -e '.decision == "BLOCKED" and .control_stability.ok == false and .control_stability.max_pair_drift_pct == 10' \
    "$work/out-masked-ctrl/baab-summary.json"

  # Control limit uses declared aa_noise_pct (1.0%), NOT the 3.0% guardrail floor -> 2.5% drift blocks.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_ctrl_25pct" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 1.0 --out-dir "$work/out-ctrl-floor"
  [ "$status" -eq 4 ]
  jq -e '.decision == "BLOCKED" and .control_stability.ok == false and .control_stability.limit_pct == 1 and .guardrail_limit_pct == 3' \
    "$work/out-ctrl-floor/baab-summary.json"

  # Dropped guardrail in BOTH before and after arms against a frozen pre-timing roster MUST return BLOCKED (exit 4).
  cat >"$work/frozen-roster.txt" <<'ROSTER'
normal.ordered_map.n4096.frost.lookup.hit_50
normal.ordered_map.n4096.std.lookup.hit_50
normal.ordered_map.n4096.frost.iter
normal.ordered_map.n4096.frost.build
ROSTER
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/after_dropped_guardrail" --after-bin "$work/after_dropped_guardrail" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --roster-file "$work/frozen-roster.txt" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-both-dropped"
  [ "$status" -eq 4 ]
  jq -e '
    .decision == "BLOCKED" and
    .roster_source == "roster_file" and
    .roster_complete == false and
    any(.roster_issues[]; .case_name == "normal.ordered_map.n4096.frost.iter" and .arm == "before") and
    any(.roster_issues[]; .case_name == "normal.ordered_map.n4096.frost.iter" and .arm == "after")
  ' "$work/out-both-dropped/baab-summary.json"

  # Non-designated control-like row in --roster-file omitted from BOTH arms with
  # fast primary and stable designated control MUST return BLOCKED (never dropped into KEEP).
  cat >"$work/before_fast_omit_ctrl_like" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.0,99.0,101.0,99,99.5,100,100,100.5,100.8,101\n'
STUB
  cat >"$work/after_fast_omit_ctrl_like" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
STUB
  chmod +x "$work/before_fast_omit_ctrl_like" "$work/after_fast_omit_ctrl_like"
  cat >"$work/ctrl-like-roster.txt" <<'ROSTER'
normal.ordered_map.n4096.frost.lookup.hit_50
normal.ordered_map.n4096.std.lookup.hit_50
normal.ordered_map.n4096.std.iter
ROSTER
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_fast_omit_ctrl_like" --after-bin "$work/after_fast_omit_ctrl_like" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --roster-file "$work/ctrl-like-roster.txt" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-ctrl-like-dropped"
  [ "$status" -eq 4 ]
  jq -e '
    .decision == "BLOCKED" and
    .roster_complete == false and
    (.expected_guardrails | index("normal.ordered_map.n4096.std.iter") != null) and
    any(.roster_issues[]; .kind == "missing" and .case_name == "normal.ordered_map.n4096.std.iter" and .arm == "before") and
    any(.roster_issues[]; .kind == "missing" and .case_name == "normal.ordered_map.n4096.std.iter" and .arm == "after")
  ' "$work/out-ctrl-like-dropped/baab-summary.json"

  # Tagged selection (--tags op=lookup) resolves the pre-timing roster uniformly
  # via FROST_BENCH_LIST_META=1 and succeeds with KEEP while excluding non-matching rows.
  cat >"$work/before_tagged" <<'STUB'
#!/usr/bin/env bash
if [[ ${FROST_BENCH_LIST:-0} == 1 ]]; then
  printf 'case\tnormal.ordered_map.n4096.frost.lookup.hit_50\toperation\t{"family":"ordered_map","crate":"frost-stored","op":"lookup","size":4096,"role":"frost","hit_rate":50,"tier":"default","tags":["default","frost","ordered_map"]}\n'
  printf 'case\tnormal.ordered_map.n4096.std.lookup.hit_50\toperation\t{"family":"ordered_map","crate":"frost-stored","op":"lookup","size":4096,"role":"control","hit_rate":50,"tier":"default","tags":["control","default","ordered_map"]}\n'
  printf 'case\tnormal.ordered_map.n4096.frost.iter\toperation\t{"family":"ordered_map","crate":"frost-stored","op":"iter","size":4096,"role":"frost","hit_rate":null,"tier":"default","tags":["default","frost","ordered_map"]}\n'
  printf 'case\tnormal.ordered_map.n4096.frost.cold_get\toperation\t{"family":"ordered_map","crate":"frost-stored","op":"cold_get","size":4096,"role":"frost","hit_rate":50,"tier":"cold","tags":["cold","frost","ordered_map"]}\n'
  exit 0
fi
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.0,99.0,101.0,99,99.5,100,100,100.5,100.8,101\n'
STUB
  cat >"$work/after_tagged" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
STUB
  cat >"$work/after_unexpected_row" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
printf 'normal.ordered_map.n4096.frost.surprise_post_timing,100,500.0,495.0,505.0,495,498,500,500,502,504,505\n'
STUB
  chmod +x "$work/before_tagged" "$work/after_tagged" "$work/after_unexpected_row"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_tagged" --after-bin "$work/after_tagged" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --tags 'op=lookup' \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-tagged-ok"
  [ "$status" -eq 0 ]
  jq -e '
    .decision == "KEEP" and
    .roster_source == "before_bin_preflight" and
    .roster_complete == true and
    (.expected_guardrails | length == 0)
  ' "$work/out-tagged-ok/baab-summary.json"

  # Explicit warm-or-cold tag selection without LLC fails closed (exit 2) before timing in BAAB too.
  FROST_BENCH_LOCK_DIR="$lock_dir" FROST_BENCH_LLC_BYTES="" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_tagged" --after-bin "$work/after_tagged" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --tags 'tier=default+cold' \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-tagged-cold-no-llc"
  [ "$status" -eq 2 ]

  # Unexpected post-timing row emitted against a frozen pre-timing roster returns BLOCKED (exit 4).
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_tagged" --after-bin "$work/after_unexpected_row" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --tags 'op=lookup' \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-unexpected"
  [ "$status" -eq 4 ]
  jq -e '
    .decision == "BLOCKED" and
    .roster_complete == false and
    any(.roster_issues[]; .kind == "unexpected" and .case_name == "normal.ordered_map.n4096.frost.surprise_post_timing")
  ' "$work/out-unexpected/baab-summary.json"

  # Unexpected extra row MUST also return BLOCKED under BOTH --no-guardrails and explicit --guardrail.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_tagged" --after-bin "$work/after_unexpected_row" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --no-guardrails \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-unexpected-no-guardrails"
  [ "$status" -eq 4 ]
  jq -e '
    .decision == "BLOCKED" and
    .roster_source == "explicit_no_guardrails" and
    .roster_complete == false and
    any(.roster_issues[]; .kind == "unexpected" and .case_name == "normal.ordered_map.n4096.frost.surprise_post_timing")
  ' "$work/out-unexpected-no-guardrails/baab-summary.json"

  cat >"$work/before_explicit_g" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.0,99.0,101.0,99,99.5,100,100,100.5,100.8,101\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2000.0,1990.0,2010.0,1990,1995,2000,2000,2005,2008,2010\n'
STUB
  cat >"$work/after_explicit_g_extra" <<'STUB'
#!/usr/bin/env bash
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,100.5,99.5,101.5,99.5,100,100.5,100.5,101,101.2,101.5\n'
printf 'normal.ordered_map.n4096.frost.iter,100,2010.0,2000.0,2020.0,2000,2005,2010,2010,2015,2018,2020\n'
printf 'normal.ordered_map.n4096.frost.extra_regress,100,9000.0,8900.0,9100.0,8900,8950,9000,9000,9050,9080,9100\n'
STUB
  chmod +x "$work/before_explicit_g" "$work/after_explicit_g_extra"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_explicit_g" --after-bin "$work/after_explicit_g_extra" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --guardrail normal.ordered_map.n4096.frost.iter \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-unexpected-explicit-g"
  [ "$status" -eq 4 ]
  jq -e '
    .decision == "BLOCKED" and
    .roster_source == "explicit_guardrails" and
    .roster_complete == false and
    any(.roster_issues[]; .kind == "unexpected" and .case_name == "normal.ordered_map.n4096.frost.extra_regress")
  ' "$work/out-unexpected-explicit-g/baab-summary.json"

  # Verified --aa-receipt binds SHA-256, identical-binary A/A calibration, control identity, and threshold rule.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/before_multi" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-cal"
  [ "$status" -eq 0 ]
  jq -e '.aa_band_derivation.method == "aa_calibration_run" and .aa_band_derivation.recommended_min_band_pct == 0' \
    "$work/out-aa-cal/baab-summary.json"

  # Valid linked A/A receipt uses a private mktemp snapshot (never clobbering a pre-existing
  # .aa-receipt.verified.json file in --out-dir), leaves zero snapshot temp files behind, and
  # binds exact SHA-256 + control match + per-arm patch metadata.
  mkdir -p "$work/out-aa-linked"
  printf 'preexisting-sentinel\n' >"$work/out-aa-linked/.aa-receipt.verified.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/out-aa-cal/baab-summary.json" \
    --aa-receipt-label 'baab/aa-demo.json' \
    --before-patched true --after-patched false --rustc 'rustc 1.99.1 (test)' \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-linked"
  [ "$status" -eq 0 ]
  [ "$(<"$work/out-aa-linked/.aa-receipt.verified.json")" = 'preexisting-sentinel' ]
  run find "$work/out-aa-linked" -maxdepth 1 -name '.aa-receipt.verified.*' ! -name '.aa-receipt.verified.json'
  [ "$status" -eq 0 ]
  [ -z "$output" ]
  jq -e '
    .decision == "KEEP" and
    .rustc == "rustc 1.99.1 (test)" and
    .before_arm_patched == true and
    .after_arm_patched == false and
    .aa_receipt == "baab/aa-demo.json" and
    .aa_band_derivation.method == "verified_aa_receipt" and
    (.aa_band_derivation.aa_receipt_sha256 | test("^[0-9a-f]{64}$")) and
    .aa_band_derivation.aa_control_case_match == true
  ' "$work/out-aa-linked/baab-summary.json"

  # Sub-10ns high-precision A/A producer-to-verifier round-trip (1.0004 ns vs 1.0006 ns):
  # producer rounds before_ns=1, after_ns=1.001, drift_pct=0.02; verifier accepts via rounding interval.
  cat >"$work/aa_sub10ns" <<'STUB'
#!/usr/bin/env bash
if [[ ${FROST_BENCH_LIST:-0} == 1 ]]; then
  printf 'case\tnormal.ordered_map.n4096.frost.lookup.hit_50\toperation\n'
  printf 'case\tnormal.ordered_map.n4096.std.lookup.hit_50\toperation\n'
  exit 0
fi
n=0
if [[ -f $AA_SUB10NS_CTR ]]; then
  n=$(<"$AA_SUB10NS_CTR")
fi
n=$((n + 1))
printf '%s\n' "$n" >"$AA_SUB10NS_CTR"
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
if [[ $n -eq 1 || $n -eq 4 ]]; then
  printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1.0004,1.0000,1.0010,1.0000,1.0002,1.0003,1.0004,1.0005,1.0008,1.0010\n'
  printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,1.0004,1.0000,1.0010,1.0000,1.0002,1.0003,1.0004,1.0005,1.0008,1.0010\n'
else
  printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1.0006,1.0000,1.0010,1.0000,1.0002,1.0005,1.0006,1.0007,1.0009,1.0010\n'
  printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,1.0006,1.0000,1.0010,1.0000,1.0002,1.0005,1.0006,1.0007,1.0009,1.0010\n'
fi
STUB
  chmod +x "$work/aa_sub10ns"
  rm -f "$work/aa_sub10ns.ctr"
  AA_SUB10NS_CTR="$work/aa_sub10ns.ctr" FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/aa_sub10ns" --after-bin "$work/aa_sub10ns" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-sub10ns"
  [ "$status" -eq 0 ]
  jq -e '.primary_pairs[0].before_ns == 1 and .primary_pairs[0].after_ns == 1.001 and .primary_pairs[0].drift_pct == 0.02' \
    "$work/out-aa-sub10ns/baab-summary.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/out-aa-sub10ns/baab-summary.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-sub10ns-verified"
  [ "$status" -eq 0 ]
  jq -e '.decision == "KEEP" and .aa_band_derivation.method == "verified_aa_receipt"' \
    "$work/out-aa-sub10ns-verified/baab-summary.json"

  # Nonexistent --aa-receipt and mismatched-control --aa-receipt both fail closed (exit 2).
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/does-not-exist.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-missing"
  [ "$status" -eq 2 ]

  jq '.control_case = "normal.other.n64.std.lookup.hit_50"' "$work/out-aa-cal/baab-summary.json" >"$work/aa-wrong-ctrl.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-wrong-ctrl.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-wrong-ctrl"
  [ "$status" -eq 2 ]

  # Declared band tighter than A/A observed max drift fails closed (exit 2).
  jq '.primary_pairs[0].after_ns = (.primary_pairs[0].before_ns * 1.054) | .primary_pairs[0].drift_pct = 5.4' \
    "$work/out-aa-cal/baab-summary.json" >"$work/aa-high-drift.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-high-drift.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-too-tight"
  [ "$status" -eq 2 ]
  [[ "$output" == *'below A/A derived minimum band'* ]]

  # Truncated primary_pairs, duplicate pair IDs, and inconsistent drift_pct all fail closed (exit 2).
  jq '.primary_pairs = [.primary_pairs[0]]' "$work/out-aa-cal/baab-summary.json" >"$work/aa-truncated.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-truncated.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-truncated"
  [ "$status" -eq 2 ]
  [[ "$output" == *'does not match 2 * rounds'* ]]

  jq '.primary_pairs[1].pair = 1' "$work/out-aa-cal/baab-summary.json" >"$work/aa-dup-pair.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-dup-pair.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-dup-pair"
  [ "$status" -eq 2 ]
  [[ "$output" == *'must be unique'* ]]

  jq '.primary_pairs[0].after_ns = (.primary_pairs[0].before_ns * 1.1) | .primary_pairs[0].drift_pct = 0' \
    "$work/out-aa-cal/baab-summary.json" >"$work/aa-bad-drift.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-bad-drift.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-bad-drift"
  [ "$status" -eq 2 ]
  [[ "$output" == *'inconsistent drift_pct'* ]]

  # Huge rounds count rejects in O(1) without allocating range(1; 2*rounds+1).
  jq '.rounds = 1000000000' "$work/out-aa-cal/baab-summary.json" >"$work/aa-huge-rounds.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/aa-huge-rounds.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-huge-rounds"
  [ "$status" -eq 2 ]
  [[ "$output" == *'does not match 2 * rounds'* ]]

  # Missing SHA-256 tool ("unavailable" digest) fails closed (exit 2) for --aa-receipt.
  mkdir -p "$work/no-sha-bin"
  local tool_name=''
  for tool_name in dirname mkdir mktemp cat cp rm jq; do
    ln -sf "$(command -v "$tool_name")" "$work/no-sha-bin/$tool_name"
  done
  local bash_exe=''
  bash_exe=$(command -v "${FROST_TEST_BASH:-bash}")
  PATH="$work/no-sha-bin" run "$bash_exe" "$baab_script" \
    --no-lock --rustc 'rustc 1.99.1 (test)' \
    --before-bin "$work/before_multi" --after-bin "$work/after_guard_ok" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --aa-receipt "$work/out-aa-cal/baab-summary.json" \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-aa-no-sha"
  [ "$status" -eq 2 ]
  [[ "$output" == *'requires a verified 64-hex SHA-256 digest'* ]]

  # Dropped guardrail in candidate arm fails closed (BLOCKED, exit 4), even with large alloc drop.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_dropped_guardrail" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --allocs-before-after 100/10 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-dropped"
  [ "$status" -eq 4 ]
  jq -e '.decision == "BLOCKED" and .roster_complete == false and (.roster_issues | length >= 2)' \
    "$work/out-dropped/baab-summary.json"

  # Malformed width row and duplicate row both fail closed (exit 1, never KEEP).
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_malformed_row" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-malformed"
  [ "$status" -eq 1 ]

  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_duplicate_row" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-dup"
  [ "$status" -eq 1 ]

  # Alloc-only drop with raw CLI flags emits KEEP_ALLOC_UNVERIFIED; with verified alloc JSON emits KEEP.
  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_flat_timing" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --allocs-before-after 100/40 --bytes-before-after 32768/16384 \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-alloc-cli"
  [ "$status" -eq 0 ]
  jq -e '.decision == "KEEP_ALLOC_UNVERIFIED" and .alloc_evidence == "unverified_cli"' \
    "$work/out-alloc-cli/baab-summary.json"

  FROST_BENCH_LOCK_DIR="$lock_dir" run "${FROST_TEST_BASH:-bash}" "$baab_script" \
    --before-bin "$work/before_multi" --after-bin "$work/after_flat_timing" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --alloc-json-before "$work/alloc-before.json" \
    --alloc-json-after "$work/alloc-after.json" \
    --alloc-case build.hash_multimap \
    --rounds 1 --aa-noise-pct 2.0 --out-dir "$work/out-alloc-json"
  [ "$status" -eq 0 ]
  jq -e '.decision == "KEEP" and .alloc_evidence == "verified_json" and .allocs_before_after == "100/40" and .bytes_before_after == "32768/16384"' \
    "$work/out-alloc-json/baab-summary.json"

  # Validate normalized ledger value grammar on emitted rows + an untimed NA fixture row.
  printf '3\tH-C1b-r1\tfrost-9fn.5\t%s\tnone\tREVERT\texotic_mphf\tmphf.random_u64.64b.n16384.hit_100.mphf_map.get\t0\t4.48\t15677.002\tNA\tNA\t0/0\t0/0\tnone:0.0%%\tuntimed pre-check revert\n' \
    "$sha_base" >>"$work/multi.tsv"
  # shellcheck disable=SC2016
  jq -Rs -e '
    (split("\n") | map(select(length > 0))) as $lines |
    ($lines[0] == "iter\thyp_id\tbead_id\tbase_sha\tcand_sha\tdecision\tbench_target\tprimary_case\trounds\taa_noise_pct\tbefore_ns\tafter_ns\tspeedup_ratio\tallocs_before_after\tbytes_before_after\tworst_guardrail_and_delta\tnotes") and
    all($lines[1:][];
      (split("\t")) as $c |
      ($c | length == 17) and
      ($c[3] | test("^[0-9a-f]{40}$")) and
      (if ($c[5] == "REVERT" or $c[5] == "BLOCKED") then ($c[4] == "none") else ($c[4] | test("^[0-9a-f]{40}$")) end) and
      ($c[5] | test("^(KEEP|KEEP_ALLOC_UNVERIFIED|REVERT|BLOCKED)$")) and
      ($c[8] | test("^[0-9]+$")) and
      ($c[9] | test("^[0-9]+(\\.[0-9]+)?$")) and
      ($c[10] | test("^([0-9]+(\\.[0-9]+)?|NA)$")) and
      ($c[11] | test("^([1-9][0-9]*(\\.[0-9]+)?|0\\.[0-9]*[1-9][0-9]*|NA)$")) and
      ($c[12] | test("^([1-9][0-9]*(\\.[0-9]+)?|0\\.[0-9]*[1-9][0-9]*|NA)$")) and
      ($c[13] | test("^([0-9]+/[0-9]+|NA)$")) and
      ($c[14] | test("^([0-9]+/[0-9]+|NA)$"))
    )
  ' "$work/multi.tsv"
}
