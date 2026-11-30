#!/usr/bin/env bash
# Capture the selected release benchmark and its symbols with samply.
set -euo pipefail
cd "$(dirname "$0")/.."
bench=${BENCH:-ordered_sets}
if [[ ! $bench =~ ^[a-zA-Z0-9_][a-zA-Z0-9_-]*$ ]]; then
  printf 'Invalid Cargo benchmark name: %s\n' "$bench" >&2
  exit 2
fi
sampler=${SAMPLY:-samply}
command -v "$sampler" >/dev/null || {
  echo 'Install samply to capture an optional CPU profile.' >&2
  exit 1
}
mkdir -p target/bench-profiles
report=$(mktemp -d "target/bench-profiles/$bench.XXXXXXXX")
printf 'Recording files in %s\n' "$report"
export CARGO_PROFILE_BENCH_DEBUG=line-tables-only
"${CARGO:-cargo}" bench --workspace --locked --all-features --bench "$bench" \
  --no-run --message-format=json-render-diagnostics >"$report/artifacts.jsonl"
# $bench in the expression is jq's bound argument.
# shellcheck disable=SC2016
binary=$("${JQ:-jq}" -ser --arg bench "$bench" '
  [.[] | select(.reason == "compiler-artifact" and .target.name == $bench and
    (.target.kind | index("bench")) and .executable != null) | .executable] | unique |
  if length == 1 then .[0] else error("expected one benchmark executable") end
' "$report/artifacts.jsonl")
unset FROST_BENCH_LIST
"$sampler" record --save-only -o "$report/profile.json.gz" -- "$binary" >"$report/bench.csv"
[[ -s $report/profile.json.gz ]] || {
  echo 'samply exited without a profile.' >&2
  exit 1
}
printf 'Open with: samply load "%s/profile.json.gz"\n' "$report"
