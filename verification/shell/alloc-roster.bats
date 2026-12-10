#!/usr/bin/env bats

setup() {
  local source_root="$BATS_TEST_DIRNAME/../.."
  local fixture="$BATS_TEST_TMPDIR/alloc roster fixture"
  mkdir -p "$fixture/scripts" "$fixture/meta"
  cp "$source_root/scripts/check-alloc-roster.sh" "$fixture/scripts/"
  chmod +x "$fixture/scripts/check-alloc-roster.sh"
  cd "$fixture" || return 1

  export ROSTER="$fixture/meta/allocation-rosters.json"
  cat >"$ROSTER" <<'JSON'
{
  "schema": "frost-alloc-rosters/v1",
  "suites": {
    "demo_alloc": [
      {"case": "alpha.case", "max_allocs": 2, "max_reallocs": 0, "max_bytes": 64},
      {"case": "beta.case", "max_allocs": 4, "max_reallocs": 1, "max_bytes": 128}
    ]
  }
}
JSON

  export STUB="$fixture/demo_alloc_stub"
  cat >"$STUB" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

mode="${STUB_MODE:-ok}"
list=0
ignored=0
json=0
exact_cases=()
filters=()
skips=()

while [ "$#" -gt 0 ]; do
  case "$1" in
    --list) list=1; shift ;;
    --ignored) ignored=1; shift ;;
    --json) json=1; shift ;;
    --skip)
      if [ "$#" -lt 2 ]; then
        echo "error: --skip requires a value" >&2
        exit 2
      fi
      skips+=("$2")
      shift 2
      ;;
    --case=*)
      val="${1#--case=}"
      if [ -z "$val" ]; then
        if [ "$mode" = "lax-cli" ]; then
          shift; continue
        fi
        echo "error: --case= requires a non-empty value" >&2
        exit 2
      fi
      exact_cases+=("$val")
      shift
      ;;
    --case)
      if [ "$#" -lt 2 ]; then
        echo "error: --case requires a value" >&2
        exit 2
      fi
      exact_cases+=("$2")
      shift 2
      ;;
    -*)
      echo "error: unknown option $1" >&2
      exit 2
      ;;
    *)
      filters+=("$1")
      shift
      ;;
  esac
done

if [ "${#exact_cases[@]}" -gt 0 ]; then
  for c in "${exact_cases[@]}"; do
    if [ "$c" != "alpha.case" ] && [ "$c" != "beta.case" ]; then
      echo "error: unknown case $c" >&2
      exit 2
    fi
  done
fi

if [ "$list" -eq 1 ]; then
  if [ "$ignored" -eq 1 ]; then
    exit 0
  fi
  if [ "${#filters[@]}" -gt 0 ] || [ "${#skips[@]}" -gt 0 ]; then
    echo "error: no cases matched filter" >&2
    exit 2
  fi
  if [ "${#exact_cases[@]}" -gt 0 ]; then
    for c in "${exact_cases[@]}"; do
      printf '%s: test\n' "$c"
    done
    exit 0
  fi
  case "$mode" in
    delete-beta)
      printf 'alpha.case: test\n'
      ;;
    dup-list)
      printf 'alpha.case: test\nalpha.case: test\nbeta.case: test\n'
      ;;
    extra-case)
      printf 'alpha.case: test\nbeta.case: test\ngamma.case: test\n'
      ;;
    *)
      printf 'alpha.case: test\nbeta.case: test\n'
      ;;
  esac
  exit 0
fi

if [ "${#filters[@]}" -gt 0 ]; then
  echo "error: no cases matched filter" >&2
  exit 2
fi

if [ "$json" -eq 1 ]; then
  if [ "${#exact_cases[@]}" -eq 1 ] && [ "${exact_cases[0]}" = "alpha.case" ]; then
    printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64}]}\n'
    exit 0
  fi
  case "$mode" in
    delete-beta | missing-json)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64}]}\n'
      ;;
    dup-json)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64},{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64},{"case":"beta.case","allocs":2,"reallocs":0,"bytes":64,"max_allocs":4,"max_reallocs":1,"max_bytes":128}]}\n'
      ;;
    extra-case)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64},{"case":"beta.case","allocs":2,"reallocs":0,"bytes":64,"max_allocs":4,"max_reallocs":1,"max_bytes":128},{"case":"gamma.case","allocs":0,"reallocs":0,"bytes":0,"max_allocs":1,"max_reallocs":0,"max_bytes":8}]}\n'
      ;;
    ceiling-drift)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":3,"max_reallocs":0,"max_bytes":64},{"case":"beta.case","allocs":2,"reallocs":0,"bytes":64,"max_allocs":4,"max_reallocs":1,"max_bytes":128}]}\n'
      ;;
    alt-platform-obs)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":2,"reallocs":0,"bytes":64,"max_allocs":2,"max_reallocs":0,"max_bytes":64},{"case":"beta.case","allocs":1,"reallocs":1,"bytes":32,"max_allocs":4,"max_reallocs":1,"max_bytes":128}]}\n'
      ;;
    *)
      printf '{"schema":"frost-alloc-accounting/v1","suite":"demo_alloc","cases":[{"case":"alpha.case","allocs":1,"reallocs":0,"bytes":16,"max_allocs":2,"max_reallocs":0,"max_bytes":64},{"case":"beta.case","allocs":2,"reallocs":0,"bytes":64,"max_allocs":4,"max_reallocs":1,"max_bytes":128}]}\n'
      ;;
  esac
  exit 0
fi
STUB
  chmod +x "$STUB"
}

@test "check-alloc-roster verifies exact roster, ceilings, and CLI checks across observed measurement variation" {
  run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" --check-cli demo_alloc --binary "$STUB"
  [ "$status" -eq 0 ]
  [[ "$output" == *"demo_alloc verified (2 cases, exact ceilings match)"* ]]
  [[ "$output" == *"CLI checks passed"* ]]

  STUB_MODE=alt-platform-obs run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -eq 0 ]
}

@test "check-alloc-roster rejects silent deletion of a registered allocation case" {
  STUB_MODE=delete-beta run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"missing case in --list: beta.case"* ]]
  [[ "$output" == *"missing case in --json: beta.case"* ]]
}

@test "check-alloc-roster rejects list-vs-json omission, duplicates, extra cases, and ceiling drift" {
  STUB_MODE=missing-json run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"missing case in --json: beta.case"* ]]

  STUB_MODE=dup-list run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"duplicate case in --list: alpha.case"* ]]

  STUB_MODE=dup-json run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"duplicate case in --json: alpha.case"* ]]

  STUB_MODE=extra-case run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"extra case in --list: gamma.case"* ]]
  [[ "$output" == *"extra case in --json: gamma.case"* ]]

  STUB_MODE=ceiling-drift run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"ceiling mismatch for alpha.case"* ]]
}

@test "check-alloc-roster --check-cli fails when malformed --case= is silently accepted" {
  STUB_MODE=lax-cli run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh --roster "$ROSTER" --check-cli demo_alloc --binary "$STUB"
  [ "$status" -ne 0 ]
  [[ "$output" == *"empty --case="* ]]
}

@test "check-alloc-roster --verify-archive validates archived cases against the roster at the recorded source_revision" {
  local repo_root="$BATS_TEST_DIRNAME/../.."
  if ! git -C "$repo_root" cat-file -e fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d:crates/frost-collections/verification/metadata/allocation-rosters.json 2>/dev/null; then
    skip "requires full perf-wave git history containing fcf9e6e0"
  fi

  # Clean 43-case allocation_accounting.json matches its recorded fcf9e6e0 roster.
  run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh \
    --repo-root "$repo_root" \
    --verify-archive "$repo_root/verification/benchmarks/perf-wave/alloc/allocation_accounting.json"
  [ "$status" -eq 0 ]
  [[ "$output" == *"allocation_accounting verified against roster at fcf9e6e0 (43 cases)"* ]]

  # A 21-case exotic archive (including xor8_retry_reuse added post-fcf9e6e0)
  # attributed to clean fcf9e6e0 MUST fail closed against fcf9e6e0's 20-case roster.
  local forged="$BATS_TEST_TMPDIR/forged-exotic-fcf9e6e0.json"
  jq '.source_revision = "fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d" | .source_dirty = false' \
    "$repo_root/verification/benchmarks/perf-wave/alloc/exotic_alloc_accounting.json" >"$forged"
  run "${FROST_TEST_BASH:-bash}" scripts/check-alloc-roster.sh \
    --repo-root "$repo_root" \
    --verify-archive "$forged"
  [ "$status" -ne 0 ]
  [[ "$output" == *"extra case in archive vs roster at fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d: exotic.build.xor8_retry_reuse"* ]]
}
