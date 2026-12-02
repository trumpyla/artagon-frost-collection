#!/usr/bin/env bats

@test "profiler receives the chosen executable even when Cargo reports other artifacts" {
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
  cat >samply-stub <<'STUB'
#!/usr/bin/env bash
set -eu
[[ $# == 6 && $1 == record && $2 == --save-only && $3 == -o && $5 == -- && $6 == "/some place/sets" ]]
[[ -z ${FROST_BENCH_LIST+x} ]]
echo 'profile data' >"$4"
echo 'benchmark output'
STUB
  chmod +x ./cargo-stub ./samply-stub
  BENCH=sets SAMPLY=./samply-stub CARGO=./cargo-stub FROST_BENCH_LIST=1 \
    run "${FROST_TEST_BASH:-bash}" scripts/bench-profile.sh
  [ "$status" -eq 0 ]
  local files=(target/bench-profiles/sets.*/bench.csv)
  [ "$(cat "${files[0]}")" = 'benchmark output' ]
}
