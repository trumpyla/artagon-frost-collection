#!/usr/bin/env bash
# Select exact workspace test cases using the verification catalog.
set -euo pipefail

if [[ $# != 1 || ($1 != list && $1 != run) ]]; then
  echo "usage: TEST_TAG=tag bash scripts/test-group.sh {list|run}" >&2
  exit 2
fi
if [[ -z ${TEST_TAG:-}${TEST_KIND:-}${TEST_ID:-}${TEST_AREA:-}${TEST_COST:-} ]]; then
  echo "set TEST_TAG, TEST_KIND, TEST_ID, TEST_AREA, or TEST_COST to select tests" >&2
  exit 2
fi

cargo=${CARGO:-cargo}
jq_bin=${JQ:-jq}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$cargo" metadata --offline --locked --no-deps --format-version 1 >"$tmp/metadata.json"
"$jq_bin" -n --arg tag "${TEST_TAG:-}" --arg kind "${TEST_KIND:-}" --arg id "${TEST_ID:-}" \
  --arg area "${TEST_AREA:-}" --arg cost "${TEST_COST:-}" --slurpfile metadata "$tmp/metadata.json" \
  -f scripts/test-group.jq verification/metadata/catalog.json crates/*/verification/metadata/catalog.json \
  >"$tmp/matches.json"
"$jq_bin" -r 'map(select(.skip)) | group_by(.skip)[] | "excluded \(length) records: \(.[0].skip)"' \
  "$tmp/matches.json" >&2
"$jq_bin" 'map(select(.id)) | sort_by(.package, .kind, .binary, .test)' "$tmp/matches.json" >"$tmp/selected.json"
if ! "$jq_bin" -e 'length > 0' "$tmp/selected.json" >/dev/null; then
  echo "no workspace test cases match the catalog filters" >&2
  exit 1
fi
if [[ $1 == list ]]; then
  "$jq_bin" -r '.[] | [.id, .package, .kind, .binary, .test] | @tsv' "$tmp/selected.json"
  exit 0
fi

# The catalog discovers Rust identifiers. Reject filter syntax embedded in a
# stored name so a bad record cannot turn an exact selection into a broad one.
# shellcheck disable=SC2016 # $suite and $cases are jq variables.
filter=$("$jq_bin" -er '
  def identifier: if test("^[A-Za-z0-9_:-]+$") then . else error("unsupported test or target name: " + .) end;
  group_by([.package, .kind, .binary]) | map(
    (.[0] | "package(=\(.package|identifier)) & kind(\(.kind|identifier)) & binary(=\(.binary|identifier))") as $suite
    | (map("test(=\(.test|identifier))") | join(" | ")) as $cases
    | "(\($suite) & (\($cases)))"
  ) | join(" | ")' "$tmp/selected.json")

args=(--locked --config-file .config/nextest.toml --profile "${NEXTEST_PROFILE:-default}")
case ${TEST_FEATURES:-all} in
  all) args+=(--all-features) ;;
  default) ;;
  *) args+=("--features=$TEST_FEATURES") ;;
esac
"$jq_bin" -r 'map(.package) | unique[]' "$tmp/selected.json" >"$tmp/packages"
"$jq_bin" -r 'map([.kind, (if .kind == "lib" then "" else .binary end)]) | unique[] | @tsv' "$tmp/selected.json" >"$tmp/targets"
while IFS= read -r package; do
  args+=(-p "$package")
done <"$tmp/packages"
while IFS=$'\t' read -r kind binary; do
  if [[ $kind == lib ]]; then
    args+=(--lib)
  else
    args+=("--$kind" "$binary")
  fi
done <"$tmp/targets"
args+=(-E "$filter")

# A successful nextest invocation alone would miss one stale name in a
# nonempty group. Compare every qualified executable case before running.
"$cargo" nextest list "${args[@]}" --message-format json >"$tmp/live.json"
"$jq_bin" -r '.[] | [.package,.kind,.binary,.test] | @tsv' "$tmp/selected.json" | LC_ALL=C sort >"$tmp/expected"
# shellcheck disable=SC2016 # $s is a jq variable.
"$jq_bin" -r '."rust-suites"[] as $s | $s.testcases | to_entries[] |
  select(.value."filter-match".status == "matches" and .value.ignored == false) |
  [$s."package-name",$s.kind,$s."binary-name",.key] | @tsv' "$tmp/live.json" | LC_ALL=C sort >"$tmp/actual"
if ! diff -u "$tmp/expected" "$tmp/actual"; then
  echo "catalog selection differs from runnable nextest cases; group was not run" >&2
  exit 1
fi
"$cargo" nextest run "${args[@]}" --no-tests fail
