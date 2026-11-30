#!/usr/bin/env bats

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_make=${FROST_TEST_MAKE:-make}
  frost_fixture="$BATS_TEST_TMPDIR/project with spaces"
  frost_cargo="$BATS_TEST_TMPDIR/cargo stub"
  mkdir -p "$frost_fixture"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$frost_fixture/Makefile"
  mkdir -p "$frost_fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" "$frost_fixture/scripts/"
  export FROST_TEST_RESULT='test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'
  export FROST_TEST_LOG="$BATS_TEST_TMPDIR/calls"
  export FROST_TEST_FAIL_COMMAND=
  unset RUSTDOCFLAGS
  unset FROST_MIRI_SURVEY_CASE
  mkdir -p "$frost_fixture/crates/member dir/src"
  touch "$frost_fixture/Cargo.toml" "$frost_fixture/Cargo.lock" \
    "$frost_fixture/rust-toolchain.toml" "$frost_fixture/crates/member dir/Cargo.toml" \
    "$frost_fixture/crates/member dir/src/lib.rs" "$frost_fixture/crates/member dir/unlisted.txt"
  export FROST_TEST_TREE='frost-collections-core v0.4.0 (/work/core) []'
  export FROST_TEST_PACKAGE_FILES=$'Cargo.toml\nCargo.toml.orig\nCargo.lock\nsrc/lib.rs'
  export FROST_TEST_METADATA='{"target_directory":"build area","packages":[{
    "name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[],"alloc":[],"std":[],"advanced":[],
      "concurrent":[],"frameworks":[],"alpha-feature":[],"zeta-feature":[]},
    "targets":[{"name":"frost","kind":["lib"]},
      {"name":"first","kind":["example"]},{"name":"second","kind":["example"]}]
  }]}'
  cat >"$frost_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
{
  printf 'CALL'
  if [[ -n ${FROST_MIRI_SURVEY_CASE:-} ]]; then
    printf ' SHARD=%s' "$FROST_MIRI_SURVEY_CASE"
  fi
  printf ' <%s>' "$@"
  printf '\n'
} >>"$FROST_TEST_LOG"
if [[ $1 == "$FROST_TEST_FAIL_COMMAND" ]]; then
  exit 31
fi
if [[ $1 == metadata ]]; then
  printf '%s\n' "$FROST_TEST_METADATA"
fi
if [[ $1 == package ]]; then
  printf '%s\n' "$FROST_TEST_PACKAGE_FILES"
fi
if [[ $1 == tree ]]; then
  printf '%s\n' "$FROST_TEST_TREE"
fi
for argument in "$@"; do
  if [[ $argument == test ]]; then
    printf '%s\n' "$FROST_TEST_RESULT"
    break
  fi
done
STUB
  chmod +x "$frost_cargo"
}

run_make() {
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" "$@"
}

use_crlf_jq() {
  frost_jq="$BATS_TEST_TMPDIR/jq stub"
  export FROST_TEST_JQ_REAL
  FROST_TEST_JQ_REAL=$(command -v jq)
  cat >"$frost_jq" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
lines=$("$FROST_TEST_JQ_REAL" "$@")
while IFS= read -r line; do
  printf '%s\r\n' "$line"
done <<< "$lines"
STUB
  chmod +x "$frost_jq"
}

@test "help and dry runs do not execute Cargo or parse metadata" {
  run_make help
  [ "$status" -eq 0 ]
  [ ! -e "$FROST_TEST_LOG" ]
  run_make -n features examples package
  [ "$status" -eq 0 ]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "the default is a build and phony targets ignore same-named files" {
  touch "$frost_fixture/all" "$frost_fixture/build"
  run_make
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL <build> <--locked> <--lib> <-p> <frost-collections>' ]
}

@test "metadata failures stop discovery before any verification command" {
  FROST_TEST_FAIL_COMMAND=metadata run_make features
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
  [[ "$(<"$FROST_TEST_LOG")" == 'CALL <metadata>'* ]]
}

@test "invalid JSON fails closed before packaging" {
  FROST_TEST_METADATA='not JSON' run_make package
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "an empty feature matrix fails instead of silently succeeding" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","features":{}}]}' \
    run_make features
  [ "$status" -ne 0 ]
  [[ "$output" == *'no isolated features found'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "isolated features exclude bundles and retain per-feature checks" {
  run_make features
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<clippy> <-p> <frost-collections> <--lib> <--no-default-features> <--features> <alpha-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<test> <-p> <frost-collections> <--no-default-features> <--features> <zeta-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'<--features> <default>'* ]]
}

@test "a failed feature check stops the loop before tests or later features" {
  FROST_TEST_FAIL_COMMAND=clippy run_make features
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" != *'<zeta-feature>'* ]]
}

@test "example discovery runs only examples and propagates execution failure" {
  FROST_TEST_FAIL_COMMAND=run run_make examples
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<run> <-p> <frost-collections> <--example> <first> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'<second>'* ]]
}

@test "package tests run on a scratch copy of the packaged file set" {
  run_make package
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <package> <--list> <--locked> <--allow-dirty> <-p> <frost-collections>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <target/package-check/workspace.'*'/Cargo.toml> <--target-dir> <target/package-check/target> <--workspace> <--all-features> <--locked>'* ]]
  scratch=("$frost_fixture"/target/package-check/workspace.*)
  [ "${#scratch[@]}" -eq 1 ]
  [ -f "${scratch[0]}/Cargo.lock" ]
  [ -f "${scratch[0]}/crates/member dir/src/lib.rs" ]
  [ -f "${scratch[0]}/crates/member dir/Cargo.toml" ]
  [ ! -e "${scratch[0]}/crates/member dir/unlisted.txt" ]
  [ ! -e "${scratch[0]}/crates/member dir/Cargo.lock" ]
}

@test "failed packaging never runs tests on an old extracted package" {
  FROST_TEST_FAIL_COMMAND=package run_make package
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "native Windows jq line endings do not enter feature arguments" {
  use_crlf_jq
  run_make features "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <alpha-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <zeta-feature>'* ]]
}

@test "native Windows jq line endings do not enter example names" {
  use_crlf_jq
  run_make examples "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--example> <first>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--example> <second>'* ]]
}

@test "native Windows jq line endings do not enter package manifest paths" {
  use_crlf_jq
  run_make package "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  scratch=("$frost_fixture"/target/package-check/workspace.*)
  [ -f "${scratch[0]}/crates/member dir/src/lib.rs" ]
}

@test "catalog-inventory names each bench target relative to its package" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections-core",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "targets":[{"name":"frost","kind":["lib"],
      "src_path":"'"$frost_fixture"'/crates/member dir/src/lib.rs"},
      {"name":"ordered_sets","kind":["bench"],
      "src_path":"'"$frost_fixture"'/crates/member dir/benches/ordered_sets.rs"}]}]}' \
    run_make catalog-inventory
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<bench> <-p> <frost-collections-core> <--locked> <--all-features> <--bench> <ordered_sets>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<inventory> <benches/ordered_sets.rs> <target/catalog-inventory/ordered_sets.list> <--root> <'"$frost_fixture"'/crates/member dir>'* ]]
}

@test "catalog-inventory accepts native Windows paths from Cargo metadata" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections-core",
    "manifest_path":"D:\\work\\crates\\core\\Cargo.toml",
    "targets":[{"name":"ordered_sets","kind":["bench"],
      "src_path":"D:\\work\\crates\\core\\benches\\ordered_sets.rs"}]}]}' \
    run_make catalog-inventory
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<inventory> <benches/ordered_sets.rs> <target/catalog-inventory/ordered_sets.list> <--root>'* ]]
}

@test "catalog-inventory fails when no package has a bench target" {
  run_make catalog-inventory
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "integer-ab keeps setup diagnostics out of its CSV stream" {
  bats_require_minimum_version 1.5.0
  frost_harness="$frost_fixture/verification/integer-optimizations/ab-harness"
  mkdir -p "$frost_harness/target/release"
  printf 'printf "prepared baseline fixture\\n"\n' >"$frost_harness/prepare-baseline.sh"
  cat >"$frost_harness/target/release/frost-integer-optimizations-ab" <<'STUB'
#!/usr/bin/env bash
printf 'case,old_min_ns,new_min_ns,old_over_new,old_repr,new_repr\n'
printf 'fixture,2,1,2,Sorted,Sorted\n'
STUB
  chmod +x "$frost_harness/target/release/frost-integer-optimizations-ab"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" integer-ab
  [ "$status" -eq 0 ]
  [ "$output" = $'case,old_min_ns,new_min_ns,old_over_new,old_repr,new_repr\nfixture,2,1,2,Sorted,Sorted' ]
  # shellcheck disable=SC2154 # set by Bats `run --separate-stderr`
  [[ "$stderr" == *'prepared baseline fixture'* ]]
}

@test "miri-survey executes all 88 shape width policy combinations" {
  run_make miri-survey MIRI_SURVEY_JOBS=1
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 88 ]
  for shape in 0 1 2 3 4 5 6 7 8 9 10; do
    for width in 32 64; do
      for policy in 0 1 2 3; do
        [[ "$(<"$FROST_TEST_LOG")" == *"CALL SHARD=$shape-$width-$policy <+nightly-2026-11-08> <miri> <test>"* ]]
      done
    done
  done
}

@test "a lane that selects tests by name fails when it executes none" {
  export FROST_TEST_RESULT='test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out'
  run_make bounded
  [ "$status" -ne 0 ]
  [[ "$output" == *'a selected test binary executed no test'* ]]
}

@test "the empty-selection guard checks each test binary" {
  frost_two="$BATS_TEST_TMPDIR/two binaries"
  cat >"$frost_two" <<'STUB'
#!/usr/bin/env bash
printf 'test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n'
printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out\n'
STUB
  chmod +x "$frost_two"
  run "$frost_bash" "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" "$frost_two"
  [ "$status" -eq 1 ]
  run "$frost_bash" "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" --total "$frost_two"
  [ "$status" -eq 0 ]
}

@test "feature isolation passes when the core package resolves without std" {
  run_make feature-isolation
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
}

@test "feature isolation fails when a no-std profile resolves std" {
  FROST_TEST_TREE='frost-collections-core v0.4.0 (/work/core) [alloc,std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves the core package with std'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "feature isolation fails when the core package is not in the tree" {
  FROST_TEST_TREE='other v1.0.0 []' run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'the core package is not in the tree'* ]]
}

@test "feature forwarding passes when each layer declares the lower layer's features" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"lower","features":{"default":["std"],"alloc":[],"std":[]},
      "targets":[{"name":"lower","kind":["lib"]}],"dependencies":[]},
    {"name":"upper","features":{"alloc":[],"std":[],"extra":[]},
      "targets":[{"name":"upper","kind":["lib"]}],
      "dependencies":[{"name":"lower","kind":null},{"name":"serde","kind":null},
        {"name":"lower","kind":"dev"}]}]}' run_make feature-forwarding
  [ "$status" -eq 0 ]
  [[ "$output" == *'every layer declares the features of the layers below it'* ]]
}

@test "feature forwarding fails when a layer drops a lower feature" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"lower","features":{"alloc":[],"std":[],"int-set":[]},
      "targets":[{"name":"lower","kind":["lib"]}],"dependencies":[]},
    {"name":"upper","features":{"alloc":[],"std":[]},
      "targets":[{"name":"upper","kind":["lib"]}],
      "dependencies":[{"name":"lower","kind":null}]}]}' run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'upper does not declare int-set of lower'* ]]
}

@test "semantic-index fails loudly with install hint when ck is absent" {
  run_make semantic-index "CK=$BATS_TEST_TMPDIR/missing-ck"
  [ "$status" -ne 0 ]
  [[ "$output" == *'brew install artagon/aitools/ck'* ]]
}

@test "semantic-index checks ck version before indexing the root" {
  frost_ck="$BATS_TEST_TMPDIR/ck stub"
  cat >"$frost_ck" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'CK <%s>\n' "$*" >>"$FROST_TEST_LOG"
if [[ $1 == --version ]]; then
  printf 'ck 0.8.1\n'
fi
STUB
  chmod +x "$frost_ck"
  run_make semantic-index "CK=$frost_ck"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == $'CK <--version>\nCK <--index .>' ]]
}

@test "tools-check runs ast-grep and reports absent optional ck and qmd" {
  frost_sg="$BATS_TEST_TMPDIR/ast-grep stub"
  cat >"$frost_sg" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'SG <%s>\n' "$*" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_sg"
  run_make tools-check "AST_GREP=$frost_sg" \
    "CK=$BATS_TEST_TMPDIR/missing-ck" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'SG <test --config sgconfig.yml>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'SG <scan --config sgconfig.yml --inspect summary crates>'* ]]
  [[ "$output" == *'ck: UNAVAILABLE'* ]]
  [[ "$output" == *'qmd: UNAVAILABLE'* ]]
}
