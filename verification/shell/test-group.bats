#!/usr/bin/env bats

setup() {
  local source_root="$BATS_TEST_DIRNAME/../.."
  local fixture="$BATS_TEST_TMPDIR/workspace with spaces"
  mkdir -p "$fixture/scripts" "$fixture/verification/metadata" "$fixture/crates/member/verification/metadata"
  cp "$source_root"/scripts/test-group.{sh,jq} "$fixture/scripts/"
  cd "$fixture" || return 1
  export FROST_GROUP_FIXTURE="$fixture"
  export CARGO="$fixture/cargo stub"
  export TEST_TAG=ordered TEST_KIND=regression TEST_AREA="" TEST_COST="" TEST_ID=""
  export TEST_FEATURES=all
  echo '{"cases":[]}' >verification/metadata/catalog.json
  cat >crates/member/verification/metadata/catalog.json <<'JSON'
{"cases":[
  {"id":"C-A","target":"tests/comparison.rs","selector":"test:domain::overlap","kind":"regression","tags":["ordered"]},
  {"id":"C-B","target":"tests/comparison.rs","selector":"test:domain::overlap_extra","kind":"property","tags":["ordered"]}
]}
JSON
  cat >"$CARGO" <<'STUB'
#!/usr/bin/env bash
set -eu
case "$1 ${2:-}" in
  "metadata "*)
    jq -n --arg p "$FROST_GROUP_FIXTURE" '{workspace_root:$p,packages:[{name:"member",
      targets:[{src_path:($p + "/crates/member/tests/comparison.rs"),name:"comparison",kind:["test"]}]}]}'
    ;;
  "nextest list")
    printf '%s\n' "$@" >listed
    cat live.json
    ;;
  "nextest run")
    printf '%s\n' "$@" >ran
    ;;
  *) exit 64 ;;
esac
STUB
  chmod +x "$CARGO"
  cat >live.json <<'JSON'
{"rust-suites":{"member::comparison":{"package-name":"member","binary-name":"comparison","kind":"test",
  "testcases":{"domain::overlap":{"filter-match":{"status":"matches"},"ignored":false}}}}}
JSON
}

@test "group run intersects labels and binds the exact case to its package and target" {
  run "${FROST_TEST_BASH:-bash}" scripts/test-group.sh run
  [ "$status" -eq 0 ]
  grep -Fx '(package(=member) & kind(test) & binary(=comparison) & (test(=domain::overlap)))' ran
  grep -Fx -- '--all-features' ran
}

@test "discovery and execution use the same requested Cargo features" {
  for TEST_FEATURES in default member/extra,member/other; do
    run "${FROST_TEST_BASH:-bash}" scripts/test-group.sh run
    [ "$status" -eq 0 ]
    for invocation in listed ran; do
      run grep -Fx -- '--all-features' "$invocation"
      [ "$status" -eq 1 ]
      if [[ $TEST_FEATURES == default ]]; then
        run grep -F -- '--features=' "$invocation"
        [ "$status" -eq 1 ]
      else
        grep -Fx -- "--features=$TEST_FEATURES" "$invocation"
      fi
    done
  done
}

@test "one missing qualified case blocks the whole group" {
  TEST_KIND=""
  run "${FROST_TEST_BASH:-bash}" scripts/test-group.sh run
  [ "$status" -ne 0 ]
  [[ "$output" == *"domain::overlap_extra"* ]]
  [ ! -e ran ]
}

@test "an ignored match cannot satisfy a catalog group" {
  jq '."rust-suites"[].testcases[].ignored = true' live.json >ignored.json
  mv ignored.json live.json
  run "${FROST_TEST_BASH:-bash}" scripts/test-group.sh run
  [ "$status" -ne 0 ]
  [ ! -e ran ]
}

@test "an empty catalog intersection fails before invoking nextest" {
  TEST_TAG="absent"
  rm live.json
  run "${FROST_TEST_BASH:-bash}" scripts/test-group.sh run
  [ "$status" -ne 0 ]
  [[ "$output" == *"no workspace test cases match"* ]]
  [ ! -e ran ]
}
