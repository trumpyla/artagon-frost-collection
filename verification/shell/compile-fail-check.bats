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
    let _actual_err = decoy_err(); //^ ACTUAL(decoy_wrong_span)
    impl_header();
    //^ TARGET(caret_above_line)
    bad_macro!(); //^ TARGET(bad_syntax)
    let _no_actual = ok_only(); //^ TARGET(missing_actual_decoy)
    let _no_target = err_only(); //^ ACTUAL(missing_target_decoy)
    let _same = same_line(); //^ TARGET(same_line_decoy) //^ ACTUAL(same_line_decoy)
}
RUST
}

emit_diag_json() {
  local target=$1 code=$2 file=$3 line=$4 primary=$5 message=$6 label=$7 out=$8
  local code_json='null'
  if [[ -n $code ]]; then
    code_json="{\"code\":\"$code\"}"
  fi
  cat >"$out" <<JSON
{"reason":"compiler-message","target":{"name":"$target"},"message":{"level":"error","code":$code_json,"message":"$message","spans":[{"file_name":"$file","line_start":$line,"line_end":$line,"is_primary":$primary,"label":"$label","expansion":null}],"children":[]}}
JSON
}

@test "grader accepts matching target, exact file, code, primary span, and offending trait text" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/diag.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/diag.json"
  [ "$status" -eq 0 ]
}

@test "grader resolves standalone caret target marker to the immediately preceding line" {
  emit_diag_json "frost_domain_downstream" "E0046" "src/lib.rs" 6 true \
    "not all trait items implemented, missing: \`is_cover_query\`" \
    "missing \`is_cover_query\` in implementation" "$fixture/caret.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    caret_above_line E0046 "is_cover_query" "$fixture/caret.json"
  [ "$status" -eq 0 ]
}

@test "grader rejects suffix-matching file path other/src/lib.rs on the same line" {
  emit_diag_json "frost_domain_downstream" "E0277" "other/src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/other_file.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/other_file.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader rejects wrong Cargo target name even when file, line, code, and trait match" {
  emit_diag_json "other_crate" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/wrong_target.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_target.json"
  [ "$status" -ne 0 ]
}

@test "grader rejects wrong-span same-code decoy firing on a different line" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'probe decoy_wrong_span failed grading'* ]]
}

@test "grader rejects non-primary span even with matching target, file, code, line, and text" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 false \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "secondary note" "$fixture/secondary.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/secondary.json"
  [ "$status" -ne 0 ]
}

@test "grader rejects wrong error code on the target line" {
  emit_diag_json "frost_domain_downstream" "E0599" "src/lib.rs" 3 true \
    "no method named \`is_subset\` found for struct \`ExtensionalDomain\`" \
    "method not found" "$fixture/wrong_code.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_code.json"
  [ "$status" -ne 0 ]
}

@test "grader rejects missing offending trait or path substring at right code and line" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`Foo: SomeOtherTrait\` is not satisfied" \
    "unrelated bound" "$fixture/wrong_trait.json"
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_trait.json"
  [ "$status" -ne 0 ]
}

@test "grader verifies macro call-site compile_error! diagnostics and rejects recursion limit" {
  cat >"$fixture/bad_syntax.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax; expected `[#[attr]...] [vis] [struct] Name(InnerInt) in LO..=HI`","spans":[{"file_name":"/macros.rs","line_start":686,"line_end":688,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":false,"label":null,"expansion":null}}}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax.json" "recursion limit"
  [ "$status" -eq 0 ]

  cat >"$fixture/bad_syntax_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_recursion.json" "recursion limit"
  [ "$status" -ne 0 ]

  cat >"$fixture/bad_syntax_warning_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"warning","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_warning_recursion.json" "recursion limit"
  [ "$status" -ne 0 ]

  cat >"$fixture/bad_syntax_child_span_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"failure-note","code":null,"message":"macro expansion failed","spans":[],"children":[{"level":"note","code":null,"message":"diagnostic detail","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":false,"label":"hit recursion limit here","expansion":null}],"children":[]}]}}
JSON
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_child_span_recursion.json" "recursion limit"
  [ "$status" -ne 0 ]
}

@test "grader rejects malformed spans with non-numeric line bounds" {
  cat >"$fixture/null_span.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":null,"line_end":3,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/null_span.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'probe sample_e0277 failed grading'* ]]
}

@test "fail-closed decoy grader passes only when ACTUAL matches and TARGET rejects" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy_good.json"
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -eq 0 ]

  emit_diag_json "frost_domain_downstream" "E0425" "src/lib.rs" 5 true \
    "cannot find value \`missing\` in this scope" \
    "not found" "$fixture/decoy_e0425.json"
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_e0425.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'did not fail with expected E0277'* ]]

  : >"$fixture/decoy_empty.json"
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_empty.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'did not fail with expected E0277'* ]]

  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    missing_actual_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing marker //^ ACTUAL(missing_actual_decoy)'* ]]

  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    missing_target_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing marker //^ TARGET(missing_target_decoy)'* ]]

  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 4 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy_on_target.json"
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_on_target.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'did not fail with expected E0277'* ]]

  cat >"$fixture/decoy_both_lines.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":5,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":4,"line_end":4,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_lines.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpectedly passed grader at TARGET marker'* ]]

  cat >"$fixture/decoy_spanning_both.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":4,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_spanning_both.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpectedly passed grader at TARGET marker'* ]]

  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    same_line_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolve to the same line'* ]]
}

@test "fail-closed decoy grader fails closed on malformed JSON or jq error during TARGET check" {
  printf '%s\n' '{not valid json' >"$fixture/malformed.json"
  run "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/malformed.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'jq grader failed'* ]]
  [[ "$output" == *'ACTUAL check failed with grader error'* ]]

  cat >"$fixture/decoy_both_for_jq_err.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":5,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":4,"line_end":4,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON

  real_jq=$(command -v "${JQ:-jq}")
  stub_jq="$BATS_TEST_TMPDIR/jq stub"
  count_file="$BATS_TEST_TMPDIR/jq-call-count"
  cat >"$stub_jq" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
count=0
if [[ -f $JQ_COUNT_FILE ]]; then
  count=$(<"$JQ_COUNT_FILE")
fi
count=$((count + 1))
printf '%s\n' "$count" >"$JQ_COUNT_FILE"
if ((count >= 2)); then
  printf 'simulated jq error on TARGET check\n' >&2
  exit "${JQ_TARGET_EXIT:-2}"
fi
exec "$REAL_JQ" "$@"
STUB
  chmod +x "$stub_jq"

  rm -f "$count_file"
  run env JQ="$stub_jq" REAL_JQ="$real_jq" JQ_COUNT_FILE="$count_file" JQ_TARGET_EXIT=2 \
    "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_for_jq_err.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'simulated jq error on TARGET check'* ]]
  [[ "$output" == *'jq grader failed'* ]]
  [[ "$output" == *'TARGET check failed with grader error'* ]]

  rm -f "$count_file"
  run env JQ="$stub_jq" REAL_JQ="$real_jq" JQ_COUNT_FILE="$count_file" JQ_TARGET_EXIT=1 \
    "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_for_jq_err.json"
  [ "$status" -ne 0 ]
  [[ "$output" == *'TARGET check failed with grader error'* ]]
}

@test "declared-probe audit checks single-line, multiline, and same-line multi-predicate cfg forms" {
  cat >"$fixture/src/probes.rs" <<'RUST'
//! Example doc comment: #[cfg(frost_compile_fail_probe = "doc_comment_ignored")]
// Commented out: #[cfg(frost_compile_fail_probe = "line_comment_ignored")]

#[cfg(frost_compile_fail_probe = "single_line_probe")]
pub fn p1() {}

#[cfg(
    frost_compile_fail_probe =
        "multiline_probe"
)]
pub fn p2() {}

#[cfg(any(frost_compile_fail_probe = "same_line_first", frost_compile_fail_probe = "same_line_second"))]
pub fn p3() {}

#[cfg(frost_compile_fail_probe = "decoy_sample")]
pub fn p4() {}
RUST

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target" \
    single_line_probe multiline_probe same_line_first same_line_second decoy_sample
  [ "$status" -eq 0 ]

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target" \
    multiline_probe same_line_first same_line_second decoy_sample
  [ "$status" -ne 0 ]
  [[ "$output" == *'declared compile-fail probe single_line_probe'* ]]

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target" \
    single_line_probe same_line_first same_line_second decoy_sample
  [ "$status" -ne 0 ]
  [[ "$output" == *'declared compile-fail probe multiline_probe'* ]]

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target" \
    single_line_probe multiline_probe same_line_first decoy_sample
  [ "$status" -ne 0 ]
  [[ "$output" == *'declared compile-fail probe same_line_second'* ]]

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target" \
    single_line_probe multiline_probe same_line_first same_line_second
  [ "$status" -ne 0 ]
  [[ "$output" == *'declared decoy probe decoy_sample'* ]]

  run "$frost_bash" "$frost_script" --verify-declared-probes \
    "$fixture/src/probes.rs" "frost_test_target"
  [ "$status" -ne 0 ]
  [[ "$output" == *'declared compile-fail probe single_line_probe'* ]]
}

@test "grader fails closed when positive sibling test fails or a negative probe compiles" {
  stub_cargo="$BATS_TEST_TMPDIR/cargo stub"
  cat >"$stub_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ $1 == test ]]; then
  printf 'simulated positive test failure\n' >&2
  exit "${FROST_CF_TEST_EXIT:-0}"
fi
if [[ $1 == rustc ]]; then
  printf 'simulated rustc stderr detail\n' >&2
  exit "${FROST_CF_RUSTC_EXIT:-0}"
fi
STUB
  chmod +x "$stub_cargo"

  FROST_CF_TEST_EXIT=101 run env CARGO="$stub_cargo" "$frost_bash" "$frost_script" \
    "$BATS_TEST_DIRNAME/../.."
  [ "$status" -ne 0 ]
  [[ "$output" == *'simulated positive test failure'* ]]

  FROST_CF_TEST_EXIT=0 FROST_CF_RUSTC_EXIT=0 run env CARGO="$stub_cargo" "$frost_bash" \
    "$frost_script" "$BATS_TEST_DIRNAME/../.."
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpectedly compiled'* ]]
  [[ "$output" == *'simulated rustc stderr detail'* ]]
}
