#!/usr/bin/env bats

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/check-compile-fail.sh"
  fixture="$BATS_TEST_TMPDIR/compile fail fixture"
  mkdir -p "$fixture/src"
  cat >"$fixture/src/lib.rs" <<'RUST'
fn demo() {
    let _ok = 1u8;
    let _bad = probe_call(); //^ TARGET(sample_e0277)
    let _decoy = decoy_ok(); //^ TARGET(decoy_wrong_span)
    let _actual_err = decoy_err();
    impl_header();
    //^ TARGET(caret_above_line)
}
RUST
}

emit_diag_json() {
  local code=$1 file=$2 line=$3 primary=$4 message=$5 label=$6 out=$7
  cat >"$out" <<JSON
{"reason":"compiler-message","message":{"level":"error","code":{"code":"$code"},"message":"$message","spans":[{"file_name":"$file","line_start":$line,"line_end":$line,"is_primary":$primary,"label":"$label"}],"children":[]}}
JSON
}

@test "grader accepts matching code, primary span on target line, and offending trait text" {
  emit_diag_json "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/diag.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" sample_e0277 E0277 "ExtensionalDomain" "$fixture/diag.json"
  [ "$status" -eq 0 ]
}

@test "grader resolves standalone caret target marker to the immediately preceding line" {
  emit_diag_json "E0046" "src/lib.rs" 6 true \
    "not all trait items implemented, missing: \`is_cover_query\`" \
    "missing \`is_cover_query\` in implementation" "$fixture/caret.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" caret_above_line E0046 "is_cover_query" "$fixture/caret.json"
  [ "$status" -eq 0 ]
}

@test "grader rejects wrong-span same-code decoy firing on a different line" {
  emit_diag_json "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'probe decoy_wrong_span failed grading'* ]]
}

@test "grader rejects non-primary span even with matching code, line, and text" {
  emit_diag_json "E0277" "src/lib.rs" 3 false \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "secondary note" "$fixture/secondary.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" sample_e0277 E0277 "ExtensionalDomain" "$fixture/secondary.json"
  [ "$status" -ne 0 ]
}

@test "grader rejects wrong error code on the target line" {
  emit_diag_json "E0599" "src/lib.rs" 3 true \
    "no method named \`is_subset\` found for struct \`ExtensionalDomain\`" \
    "method not found" "$fixture/wrong_code.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_code.json"
  [ "$status" -ne 0 ]
}

@test "grader rejects missing offending trait or path substring at right code and line" {
  emit_diag_json "E0277" "src/lib.rs" 3 true \
    "the trait bound \`Foo: SomeOtherTrait\` is not satisfied" \
    "unrelated bound" "$fixture/wrong_trait.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "src/lib.rs" sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_trait.json"
  [ "$status" -ne 0 ]
}

@test "grader fails closed when positive sibling fails or a negative probe compiles" {
  stub_cargo="$BATS_TEST_TMPDIR/cargo stub"
  cat >"$stub_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ $1 == check ]]; then
  exit "${FROST_CF_CHECK_EXIT:-0}"
fi
if [[ $1 == rustc ]]; then
  exit "${FROST_CF_RUSTC_EXIT:-0}"
fi
STUB
  chmod +x "$stub_cargo"

  FROST_CF_CHECK_EXIT=101 run env CARGO="$stub_cargo" "$frost_bash" "$frost_script" \
    "$BATS_TEST_DIRNAME/../.."
  [ "$status" -ne 0 ]

  FROST_CF_CHECK_EXIT=0 FROST_CF_RUSTC_EXIT=0 run env CARGO="$stub_cargo" "$frost_bash" \
    "$frost_script" "$BATS_TEST_DIRNAME/../.."
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpectedly compiled'* ]]
}
