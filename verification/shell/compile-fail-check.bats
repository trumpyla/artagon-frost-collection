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
    bounded_domain_inverted!(); //^ TARGET(e0080_const_bounds)
}
RUST
}

run_capture() {
  stdout_file="$BATS_TEST_TMPDIR/cmd.stdout"
  stderr_file="$BATS_TEST_TMPDIR/cmd.stderr"
  : >"$stdout_file"
  : >"$stderr_file"
  if "$@" >"$stdout_file" 2>"$stderr_file"; then
    status=0
  else
    status=$?
  fi
  stderr_text=$(<"$stderr_file")
}

run_capture_in_dir() {
  local dir=$1
  shift
  stdout_file="$BATS_TEST_TMPDIR/cmd.stdout"
  stderr_file="$BATS_TEST_TMPDIR/cmd.stderr"
  : >"$stdout_file"
  : >"$stderr_file"
  if (cd -- "$dir" && "$@") >"$stdout_file" 2>"$stderr_file"; then
    status=0
  else
    status=$?
  fi
  stderr_text=$(<"$stderr_file")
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
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/diag.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]
}

@test "grader resolves standalone caret target marker to the immediately preceding line" {
  emit_diag_json "frost_domain_downstream" "E0046" "src/lib.rs" 6 true \
    "not all trait items implemented, missing: \`is_cover_query\`" \
    "missing \`is_cover_query\` in implementation" "$fixture/caret.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    caret_above_line E0046 "is_cover_query" "$fixture/caret.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]
}

@test "grader rejects suffix-matching file path other/src/lib.rs on the same line" {
  emit_diag_json "frost_domain_downstream" "E0277" "other/src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/other_file.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/other_file.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader rejects wrong Cargo target name even when file, line, code, and trait match" {
  emit_diag_json "other_crate" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/wrong_target.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_target.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader rejects wrong-span same-code decoy firing on a different line" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe decoy_wrong_span failed grading'* ]]
}

@test "grader rejects non-primary span even with matching target, file, code, line, and text" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 false \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "secondary note" "$fixture/secondary.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/secondary.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader rejects wrong error code on the target line" {
  emit_diag_json "frost_domain_downstream" "E0599" "src/lib.rs" 3 true \
    "no method named \`is_subset\` found for struct \`ExtensionalDomain\`" \
    "method not found" "$fixture/wrong_code.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_code.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader rejects missing offending trait or path substring at right code and line" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`Foo: SomeOtherTrait\` is not satisfied" \
    "unrelated bound" "$fixture/wrong_trait.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/wrong_trait.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]
}

@test "grader verifies macro call-site compile_error! diagnostics and rejects recursion limit" {
  cat >"$fixture/bad_syntax.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax; expected `[#[attr]...] [vis] [struct] Name(InnerInt) in LO..=HI`","spans":[{"file_name":"/macros.rs","line_start":686,"line_end":688,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":false,"label":null,"expansion":null}}}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax.json" "recursion limit"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  cat >"$fixture/bad_syntax_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_recursion.json" "recursion limit"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe bad_syntax failed grading'* ]]

  cat >"$fixture/bad_syntax_warning_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"warning","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_warning_recursion.json" "recursion limit"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe bad_syntax failed grading'* ]]

  cat >"$fixture/bad_syntax_child_span_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":null,"message":"invalid `bounded_domain!` syntax","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"failure-note","code":null,"message":"macro expansion failed","spans":[],"children":[{"level":"note","code":null,"message":"diagnostic detail","spans":[{"file_name":"src/lib.rs","line_start":8,"line_end":8,"is_primary":false,"label":"hit recursion limit here","expansion":null}],"children":[]}]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad_syntax "" "invalid \`bounded_domain!\` syntax" "$fixture/bad_syntax_child_span_recursion.json" "recursion limit"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe bad_syntax failed grading'* ]]
}

@test "grader enforces recursion limit veto on E0080 bounded_domain! diagnostics" {
  cat >"$fixture/e0080_clean.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0080"},"message":"evaluation panicked: bounded_domain! lower bound must be <= upper bound","spans":[{"file_name":"/macros.rs","line_start":500,"line_end":502,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":12,"line_end":12,"is_primary":false,"label":null,"expansion":null}}}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    e0080_const_bounds E0080 "bounded_domain! lower bound must be <= upper bound" \
    "$fixture/e0080_clean.json" "recursion limit"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  cat >"$fixture/e0080_warning_recursion.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0080"},"message":"evaluation panicked: bounded_domain! lower bound must be <= upper bound","spans":[{"file_name":"/macros.rs","line_start":500,"line_end":502,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":12,"line_end":12,"is_primary":false,"label":null,"expansion":null}}}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"warning","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":12,"line_end":12,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    e0080_const_bounds E0080 "bounded_domain! lower bound must be <= upper bound" \
    "$fixture/e0080_warning_recursion.json" "recursion limit"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe e0080_const_bounds failed grading'* ]]
}

@test "grader unconditionally rejects unexpected_cfgs diagnostics alongside expected probe errors" {
  cat >"$fixture/unexpected_cfg_error.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `unscheduled`","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/unexpected_cfg_error.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]

  cat >"$fixture/unexpected_cfg_warning.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"other_crate"},"message":{"level":"warning","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `unscheduled`","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/unexpected_cfg_warning.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]

  cat >"$fixture/decoy_with_unexpected_cfg.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":5,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `nested_unscheduled`","spans":[{"file_name":"src/lib.rs","line_start":5,"line_end":5,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_with_unexpected_cfg.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not fail with expected E0277'* ]]
}

@test "grader rejects malformed spans with non-numeric line bounds and returns exit 2 on malformed JSON" {
  cat >"$fixture/null_span.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":null,"line_end":3,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/null_span.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe sample_e0277 failed grading'* ]]

  printf '%s\n' '{not valid json' >"$fixture/grade_malformed.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/grade_malformed.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq grader failed'* ]]
  [[ "$stderr_text" == *'probe sample_e0277 could not be graded'* ]]
}

@test "fail-closed decoy grader passes only when ACTUAL matches and TARGET rejects" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy_good.json"
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  emit_diag_json "frost_domain_downstream" "E0425" "src/lib.rs" 5 true \
    "cannot find value \`missing\` in this scope" \
    "not found" "$fixture/decoy_e0425.json"
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_e0425.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not fail with expected E0277'* ]]

  : >"$fixture/decoy_empty.json"
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_empty.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not fail with expected E0277'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    missing_actual_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'missing marker //^ ACTUAL(missing_actual_decoy)'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    missing_target_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'missing marker //^ TARGET(missing_target_decoy)'* ]]

  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 4 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/decoy_on_target.json"
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_on_target.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not fail with expected E0277'* ]]

  cat >"$fixture/decoy_both_lines.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":5,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":4,"line_end":4,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_lines.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly passed grader at TARGET marker'* ]]

  cat >"$fixture/decoy_spanning_both.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"the trait bound `LocalContinuum: ExtensionalDomain` is not satisfied","spans":[{"file_name":"src/lib.rs","line_start":4,"line_end":5,"is_primary":true,"label":"required by bound","expansion":null}],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_spanning_both.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly passed grader at TARGET marker'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    same_line_decoy E0277 "ExtensionalDomain" "$fixture/decoy_good.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'resolve to the same line'* ]]
}

@test "fail-closed decoy grader fails closed on malformed JSON or jq error during TARGET check" {
  printf '%s\n' '{not valid json' >"$fixture/malformed.json"
  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/malformed.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq grader failed'* ]]
  [[ "$stderr_text" == *'ACTUAL check failed with grader error'* ]]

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
  run_capture env JQ="$stub_jq" REAL_JQ="$real_jq" JQ_COUNT_FILE="$count_file" JQ_TARGET_EXIT=2 \
    "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_for_jq_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'simulated jq error on TARGET check'* ]]
  [[ "$stderr_text" == *'jq grader failed'* ]]
  [[ "$stderr_text" == *'TARGET check failed with grader error'* ]]

  rm -f "$count_file"
  run_capture env JQ="$stub_jq" REAL_JQ="$real_jq" JQ_COUNT_FILE="$count_file" JQ_TARGET_EXIT=1 \
    "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/decoy_both_for_jq_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'TARGET check failed with grader error'* ]]
}

@test "unexpected_cfgs anti-vacuity JSON checker requires error-level unexpected_cfgs for exact target" {
  cat >"$fixture/ucfg_ok.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `e0433_private_path`","spans":[],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/ucfg_ok.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  cat >"$fixture/ucfg_warn.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"warning","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `e0433_private_path`","spans":[],"children":[]}}
JSON
  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/ucfg_warn.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]

  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "other_crate" "$fixture/ucfg_ok.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]

  emit_diag_json "frost_domain_downstream" "E0425" "src/lib.rs" 3 true \
    "cannot find value \`missing\`" "not found" "$fixture/ucfg_other_err.json"
  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/ucfg_other_err.json"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]

  printf '%s\n' '{bad json' >"$fixture/ucfg_bad.json"
  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/ucfg_bad.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq unexpected_cfgs grader failed'* ]]
}

@test "CLI subcommands return exit 2 with empty stdout on tool failures, unreadable files, and dangling symlinks" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/tool_err.json"

  run_capture env JQ=false "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/tool_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq grader failed'* ]]

  run_capture env JQ=false "$frost_bash" "$frost_script" --grade-decoy-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "$fixture/tool_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq grader failed'* ]]

  run_capture env JQ=false "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/tool_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq unexpected_cfgs grader failed'* ]]

  cp "$fixture/src/lib.rs" "$fixture/unreadable.rs"
  cp "$fixture/tool_err.json" "$fixture/unreadable.json"
  chmod 000 "$fixture/unreadable.rs" "$fixture/unreadable.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/unreadable.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/tool_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read source file'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/unreadable.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read compiler JSON file'* ]]

  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$fixture/unreadable.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read compiler JSON file'* ]]

  chmod 600 "$fixture/unreadable.rs" "$fixture/unreadable.json"

  ln -s "$fixture/nonexistent_target.rs" "$fixture/dangling.rs"
  ln -s "$fixture/nonexistent_target.json" "$fixture/dangling.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/dangling.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/tool_err.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read source file'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "$fixture/dangling.json"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read compiler JSON file'* ]]
}

@test "CLI subcommands handle dash-prefixed relative source and JSON filenames safely" {
  cp "$fixture/src/lib.rs" "$fixture/-probe.rs"
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/-grade.json"
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 5 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/-decoy.json"
  cat >"$fixture/-ucfg.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value","spans":[],"children":[]}}
JSON

  run_capture_in_dir "$fixture" "$frost_bash" "$frost_script" --grade-json \
    "-probe.rs" "frost_domain_downstream" "src/lib.rs" \
    sample_e0277 E0277 "ExtensionalDomain" "-grade.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  run_capture_in_dir "$fixture" "$frost_bash" "$frost_script" --grade-decoy-json \
    "-probe.rs" "frost_domain_downstream" "src/lib.rs" \
    decoy_wrong_span E0277 "ExtensionalDomain" "-decoy.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  run_capture_in_dir "$fixture" "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "-ucfg.json"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]
}

@test "rustc check-cfg + forbid(unexpected_cfgs) and build.rs enforce completeness on deep comments, escapes, raw strings, path, and include" {
  frost_rustc=${RUSTC:-rustc}
  if ! command -v "$frost_rustc" >/dev/null 2>&1; then
    skip "rustc binary is not installed on this host"
  fi

  rustc_dir="$BATS_TEST_TMPDIR/rustc check cfg"
  mkdir -p "$rustc_dir/nested"

  domain_build_rs="$BATS_TEST_DIRNAME/../../crates/frost-collections/verification/domain-downstream/build.rs"
  int_build_rs="$BATS_TEST_DIRNAME/../../crates/frost-collections/verification/int-key-downstream/build.rs"
  cmp -s "$domain_build_rs" "$int_build_rs"

  run_capture "$frost_rustc" --edition 2024 "$domain_build_rs" -o "$rustc_dir/build_script"
  [ "$status" -eq 0 ]

  run_capture env -u FROST_COMPILE_FAIL_EXPECTED_PROBES "$rustc_dir/build_script"
  [ "$status" -eq 0 ]
  [[ "$(<"$stdout_file")" == *'cargo::rerun-if-env-changed=FROST_COMPILE_FAIL_EXPECTED_PROBES'* ]]
  [[ "$(<"$stdout_file")" == *'cargo::rustc-check-cfg=cfg(frost_compile_fail_probe, values(any()))'* ]]

  run_capture env FROST_COMPILE_FAIL_EXPECTED_PROBES="" "$rustc_dir/build_script"
  [ "$status" -eq 0 ]
  [[ "$(<"$stdout_file")" == *'cargo::rustc-check-cfg=cfg(frost_compile_fail_probe, values())'* ]]

  run_capture env FROST_COMPILE_FAIL_EXPECTED_PROBES=$'alpha\r\nbeta' "$rustc_dir/build_script"
  [ "$status" -eq 0 ]
  [[ "$(<"$stdout_file")" == *'cargo::rustc-check-cfg=cfg(frost_compile_fail_probe, values("alpha", "beta"))'* ]]

  run_capture env FROST_COMPILE_FAIL_EXPECTED_PROBES=$'\xff' "$rustc_dir/build_script"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *'FROST_COMPILE_FAIL_EXPECTED_PROBES must be valid UTF-8'* ]]

  cat >"$rustc_dir/nested/external_mod.rs" <<'RUST'
#[cfg(frost_compile_fail_probe = "path_probe")]
pub fn p_path() {}
RUST

  cat >"$rustc_dir/nested/included_part.rs" <<'RUST'
#[cfg(frost_compile_fail_probe = "include_probe")]
pub fn p_include() {}
RUST

  open_25="/* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /*"
  close_25="*/ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */"
  cat >"$rustc_dir/lib.rs" <<RUST
#![forbid(unsafe_code)]
#![forbid(unexpected_cfgs)]

${open_25} depth-25 nested block comment ${close_25}
#[cfg(frost_compile_fail_probe = "after_depth25")]
pub fn p_depth25() {}

#[cfg(frost_compile_fail_probe = "\\x61")]
pub fn p_hex_escape() {}

#[cfg(frost_compile_fail_probe = "\\u{62}")]
pub fn p_unicode_escape() {}

#[cfg(frost_compile_fail_probe = r#"raw_probe"#)]
pub fn p_raw() {}

#[cfg(frost_compile_fail_probe = "line\\nbreak")]
pub fn p_cooked_newline() {}

#[cfg(frost_compile_fail_probe = r"line\\nbreak")]
pub fn p_raw_backslash_n() {}

#[path = "nested/external_mod.rs"]
pub mod ext;

include!("nested/included_part.rs");

pub fn non_cfg_binding() -> &'static str {
    let frost_compile_fail_probe = "not_a_cfg_probe";
    frost_compile_fail_probe
}
RUST

  full_cfg='cfg(frost_compile_fail_probe, values("after_depth25", "a", "b", "raw_probe", "line\nbreak", "line\\nbreak", "path_probe", "include_probe"))'
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --check-cfg "$full_cfg" \
    "$rustc_dir/lib.rs" -o "$rustc_dir/ok.rlib"
  [ "$status" -eq 0 ]

  # Empty values() must fail closed with unexpected_cfgs.
  run_capture "$frost_rustc" --edition 2024 --crate-type lib \
    --check-cfg 'cfg(frost_compile_fail_probe, values())' \
    "$rustc_dir/lib.rs" -o "$rustc_dir/empty.rlib"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *"unexpected \`cfg\` condition value"* ]]

  # Omitting any one probe (depth-25, cooked newline vs raw backslash-n, path, include) must fail.
  missing_depth25='cfg(frost_compile_fail_probe, values("a", "b", "raw_probe", "line\nbreak", "line\\nbreak", "path_probe", "include_probe"))'
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --check-cfg "$missing_depth25" \
    "$rustc_dir/lib.rs" -o "$rustc_dir/no_d25.rlib"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *'after_depth25'* ]]

  missing_raw_bs='cfg(frost_compile_fail_probe, values("after_depth25", "a", "b", "raw_probe", "line\nbreak", "path_probe", "include_probe"))'
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --check-cfg "$missing_raw_bs" \
    "$rustc_dir/lib.rs" -o "$rustc_dir/no_raw_bs.rlib"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *"unexpected \`cfg\` condition value"* ]]

  missing_path='cfg(frost_compile_fail_probe, values("after_depth25", "a", "b", "raw_probe", "line\nbreak", "line\\nbreak", "include_probe"))'
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --check-cfg "$missing_path" \
    "$rustc_dir/lib.rs" -o "$rustc_dir/no_path.rlib"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *'path_probe'* ]]

  missing_include='cfg(frost_compile_fail_probe, values("after_depth25", "a", "b", "raw_probe", "line\nbreak", "line\\nbreak", "path_probe"))'
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --check-cfg "$missing_include" \
    "$rustc_dir/lib.rs" -o "$rustc_dir/no_inc.rlib"
  [ "$status" -ne 0 ]
  [[ "$stderr_text" == *'include_probe'* ]]
}

@test "production schedule enforces anti-vacuity gates, allowlist env, E0080/syntax recursion-limit vetoes, and unexpected_cfgs veto" {
  stub_cargo="$BATS_TEST_TMPDIR/prod cargo stub"
  cat >"$stub_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
subcmd=$1
shift
manifest=''
cfg_val=''
while (($# > 0)); do
  case "$1" in
    --manifest-path)
      manifest=$2
      shift 2
      ;;
    --cfg)
      cfg_val=$2
      shift 2
      ;;
    *)
      shift
      ;;
  esac
done

case "$manifest" in
  *domain-downstream/Cargo.toml)
    target="frost_domain_downstream"
    ;;
  *int-key-downstream/Cargo.toml)
    target="frost_int_downstream"
    ;;
  *)
    printf 'unexpected manifest %s\n' "$manifest" >&2
    exit 98
    ;;
esac
source_file="${manifest%/Cargo.toml}/src/lib.rs"

if [[ $subcmd == check ]]; then
  if [[ ${FROST_COMPILE_FAIL_EXPECTED_PROBES+x} != x || -n $FROST_COMPILE_FAIL_EXPECTED_PROBES ]]; then
    printf 'expected empty FROST_COMPILE_FAIL_EXPECTED_PROBES on anti-vacuity check\n' >&2
    exit 99
  fi
  case "${STUB_GATE_MODE:-ok}" in
    compile_ok)
      exit 0
      ;;
    wrong_err)
      printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"E0425"},"message":"unrelated error","spans":[],"children":[]}}\n' "$target"
      exit 101
      ;;
    ok)
      printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value","spans":[],"children":[]}}\n' "$target"
      exit 101
      ;;
  esac
fi

if [[ -z ${FROST_COMPILE_FAIL_EXPECTED_PROBES:-} ]]; then
  printf 'expected non-empty FROST_COMPILE_FAIL_EXPECTED_PROBES on %s\n' "$subcmd" >&2
  exit 99
fi

if [[ $subcmd == test ]]; then
  if [[ -n ${STUB_TEST_EXIT:-} && ${STUB_TEST_EXIT:-0} -ne 0 ]]; then
    printf 'simulated positive test failure\n' >&2
    exit "$STUB_TEST_EXIT"
  fi
  exit 0
fi

if [[ $subcmd == rustc ]]; then
  if [[ ${STUB_RUSTC_EXIT:-101} -eq 0 ]]; then
    printf 'simulated rustc stderr detail\n' >&2
    exit 0
  fi
  probe=${cfg_val#frost_compile_fail_probe=\"}
  probe=${probe%\"}
  if [[ $'\n'"$FROST_COMPILE_FAIL_EXPECTED_PROBES"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
    printf 'probe %s missing from FROST_COMPILE_FAIL_EXPECTED_PROBES\n' "$probe" >&2
    exit 99
  fi

  marker_kind=TARGET
  if [[ $probe == decoy_* ]]; then
    marker_kind=ACTUAL
  fi
  marker="//^ ${marker_kind}(${probe})"
  line_no=0
  found=0
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    line_no=$((line_no + 1))
    if [[ $line == *"$marker"* ]]; then
      prefix=${line%%"$marker"*}
      trimmed=${prefix//[[:space:]]/}
      if [[ -z $trimmed ]]; then
        found=$((line_no - 1))
      else
        found=$line_no
      fi
      break
    fi
  done <"$source_file"

  case "$probe" in
    e0433_*) code_json='{"code":"E0433"}' ;;
    e0277_* | decoy_*) code_json='{"code":"E0277"}' ;;
    e0119_*) code_json='{"code":"E0119"}' ;;
    e0369_*) code_json='{"code":"E0369"}' ;;
    e0271_*) code_json='{"code":"E0271"}' ;;
    e0046_*) code_json='{"code":"E0046"}' ;;
    e0080_*) code_json='{"code":"E0080"}' ;;
    e0308_*) code_json='{"code":"E0308"}' ;;
    bounded_domain_bad_syntax) code_json='null' ;;
    *)
      printf 'unrecognized probe %s\n' "$probe" >&2
      exit 97
      ;;
  esac

  msg='__private ExtensionalDomain Interval<LocalContinuum> LowerEnd UpperEnd DensityFor Discrete CoveredDomain IntervalKey WordCodec OrderedDomain BoundedCardinality Ranked CoverSpec BoundedSpec is_cover_query bounded_domain! lower bound must be <= upper bound invalid `bounded_domain!` syntax Interval<Instant> OrderId IntKey IntWord'
  printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":%s,"message":"%s","spans":[{"file_name":"src/lib.rs","line_start":%s,"line_end":%s,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    "$target" "$code_json" "$msg" "$found" "$found"

  if [[ ${STUB_INJECT_RECURSION:-} == "$probe" ]]; then
    printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"warning","code":null,"message":"recursion limit reached while expanding `bounded_domain!`","spans":[{"file_name":"src/lib.rs","line_start":%s,"line_end":%s,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
      "$target" "$found" "$found"
  fi

  if [[ ${STUB_INJECT_UNEXPECTED_CFG:-} == "$probe" ]]; then
    printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `nested_unscheduled`","spans":[],"children":[]}}\n' \
      "$target"
  fi
  exit 101
fi
STUB
  chmod +x "$stub_cargo"

  repo_root="$BATS_TEST_DIRNAME/../.."

  # 1. Clean baseline exercises all 60 runs / 34 probes / 3 positive / 1 decoy / 2 gates.
  run_capture env CARGO="$stub_cargo" "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 0 ]
  [[ "$(<"$stdout_file")" == *'Verified 60 structured compile-fail probe runs across 34 probes (3 positive sibling test runs + 1 fail-closed wrong-span decoy rejected + 2 unexpected_cfgs anti-vacuity gates).'* ]]

  # 2. Anti-vacuity gate fails closed if empty allowlist compiles or lacks unexpected_cfgs.
  run_capture env CARGO="$stub_cargo" STUB_GATE_MODE=compile_ok "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly compiled with empty allowlist'* ]]

  run_capture env CARGO="$stub_cargo" STUB_GATE_MODE=wrong_err "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]

  # 3. Both production bounded_domain! probes reject warning-level recursion limit.
  run_capture env CARGO="$stub_cargo" STUB_INJECT_RECURSION=e0080_bounded_domain_inverted_range \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe e0080_bounded_domain_inverted_range failed grading'* ]]

  run_capture env CARGO="$stub_cargo" STUB_INJECT_RECURSION=bounded_domain_bad_syntax \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe bounded_domain_bad_syntax failed grading'* ]]

  # 4. Production schedule vetoes unexpected_cfgs alongside a matching negative error.
  run_capture env CARGO="$stub_cargo" STUB_INJECT_UNEXPECTED_CFG=e0433_private_path \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe e0433_private_path failed grading'* ]]

  # 5. Positive sibling failure and unexpected negative-probe compilation fail closed.
  run_capture env CARGO="$stub_cargo" STUB_TEST_EXIT=101 "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 101 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'simulated positive test failure'* ]]

  run_capture env CARGO="$stub_cargo" STUB_RUSTC_EXIT=0 "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly compiled'* ]]
  [[ "$stderr_text" == *'simulated rustc stderr detail'* ]]
}
