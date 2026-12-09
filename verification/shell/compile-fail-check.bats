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

collect_build_rs_check_cfg_args() {
  local build_bin=$1 expected_env=$2 has_env=$3 line=''
  check_cfg_args=()
  if [[ $has_env == unset ]]; then
    run_capture env -u FROST_COMPILE_FAIL_EXPECTED_PROBES "$build_bin"
  else
    run_capture env FROST_COMPILE_FAIL_EXPECTED_PROBES="$expected_env" "$build_bin"
  fi
  [ "$status" -eq 0 ]
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%$'\r'}
    if [[ $line == cargo::rustc-check-cfg=* ]]; then
      check_cfg_args+=("--check-cfg=${line#cargo::rustc-check-cfg=}")
    elif [[ $line == cargo:rustc-check-cfg=* ]]; then
      check_cfg_args+=("--check-cfg=${line#cargo:rustc-check-cfg=}")
    fi
  done <"$stdout_file"
  [ "${#check_cfg_args[@]}" -gt 0 ]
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

@test "probe-name validator enforces ASCII identifier names and rejects escapes, spaces, quotes, and newlines" {
  for good in a b raw_probe e0277_local_continuum_extensional PROBE_09; do
    run_capture "$frost_bash" "$frost_script" --validate-probe-name "$good"
    [ "$status" -eq 0 ]
    [ ! -s "$stdout_file" ]
    [ ! -s "$stderr_file" ]
  done

  for bad in "" "alpha beta" 'alpha\nbeta' $'alpha\nbeta' 'alpha"beta' "alpha-beta"; do
    run_capture "$frost_bash" "$frost_script" --validate-probe-name "$bad"
    [ "$status" -eq 2 ]
    [ ! -s "$stdout_file" ]
    [[ "$stderr_text" == *'invalid compile-fail probe name'* ]]
  done
}

@test "dep-info source-inventory checker handles continuations, escaped spaces, multi-profile unions, and unlinked files" {
  inv_crate="$BATS_TEST_TMPDIR/inventory crate"
  mkdir -p "$inv_crate/src/sub" "$BATS_TEST_TMPDIR/empty_inv_src"
  : >"$inv_crate/src/lib.rs"
  : >"$inv_crate/src/my probe.rs"
  : >"$inv_crate/src/sub/mod.rs"

  cat >"$inv_crate/profile1.d" <<'DEP'
target/libfoo.rlib: src/lib.rs \
  src/my\ probe.rs

src/lib.rs:
DEP
  cat >"$inv_crate/profile2.d" <<'DEP'
target/libfoo_all.rlib: src/lib.rs src/sub/mod.rs
DEP

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_crate/src" "$inv_crate/profile1.d" "$inv_crate/profile2.d"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  : >"$inv_crate/src/orphan.rs"
  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_crate/src" "$inv_crate/profile1.d" "$inv_crate/profile2.d"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unlinked Rust source file'* ]]
  [[ "$stderr_text" == *'orphan.rs'* ]]

  : >"$inv_crate/empty.d"
  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_crate/src" "$inv_crate/empty.d"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'contains no compiler dependencies'* ]]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$BATS_TEST_TMPDIR/empty_inv_src" "$inv_crate/profile1.d"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'no Rust source files'* ]]
}

@test "CLI subcommands return exit 2 with empty stdout on tool failures, unreadable files, and dangling symlinks" {
  emit_diag_json "frost_domain_downstream" "E0277" "src/lib.rs" 3 true \
    "the trait bound \`LocalContinuum: ExtensionalDomain\` is not satisfied" \
    "required by bound" "$fixture/tool_err.json"
  printf 'target/lib.rlib: src/lib.rs\n' >"$fixture/tool_err.d"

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

  run_capture env JQ=false "$frost_bash" "$frost_script" --check-source-inventory \
    "$fixture/src" "$fixture/tool_err.d"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'jq dep-info parser failed'* ]]

  if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
    cp "$fixture/src/lib.rs" "$fixture/unreadable.rs"
    cp "$fixture/tool_err.json" "$fixture/unreadable.json"
    cp "$fixture/tool_err.d" "$fixture/unreadable.d"
    chmod 000 "$fixture/unreadable.rs" "$fixture/unreadable.json" "$fixture/unreadable.d"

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

    run_capture "$frost_bash" "$frost_script" --check-source-inventory \
      "$fixture/src" "$fixture/unreadable.d"
    [ "$status" -eq 2 ]
    [ ! -s "$stdout_file" ]
    [[ "$stderr_text" == *'cannot read dep-info file'* ]]

    chmod 600 "$fixture/unreadable.rs" "$fixture/unreadable.json" "$fixture/unreadable.d"
  fi

  ln -s "$fixture/nonexistent_target.rs" "$fixture/dangling.rs"
  ln -s "$fixture/nonexistent_target.json" "$fixture/dangling.json"
  ln -s "$fixture/nonexistent_target.d" "$fixture/dangling.d"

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

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$fixture/src" "$fixture/dangling.d"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'cannot read dep-info file'* ]]
}

@test "CLI subcommands handle dash-prefixed relative source, JSON, and dep-info filenames safely" {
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
  printf 'target/lib.rlib: src/lib.rs\n' >"$fixture/-dep.d"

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

  run_capture_in_dir "$fixture" "$frost_bash" "$frost_script" --check-source-inventory \
    "src" "-dep.d"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]
}

@test "real build.rs piped to rustc + dep-info inventory enforce completeness across deep comments, escapes, raw strings, path, include, unlinked modules, and test-mode guards" {
  frost_rustc=${RUSTC:-rustc}
  if ! command -v "$frost_rustc" >/dev/null 2>&1 \
    || ! RUSTUP_AUTO_INSTALL=0 "$frost_rustc" --version >/dev/null 2>&1; then
    skip "usable rustc binary is not installed on this host"
  fi

  rustc_dir="$BATS_TEST_TMPDIR/rustc check cfg"
  mkdir -p "$rustc_dir/src" "$rustc_dir/nested"

  domain_build_rs="$BATS_TEST_DIRNAME/../../crates/frost-collections/verification/domain-downstream/build.rs"
  int_build_rs="$BATS_TEST_DIRNAME/../../crates/frost-collections/verification/int-key-downstream/build.rs"
  profile_build_rs="$BATS_TEST_DIRNAME/../../crates/frost-collections/verification/profile-downstream/build.rs"
  cmp -s "$domain_build_rs" "$int_build_rs"
  cmp -s "$domain_build_rs" "$profile_build_rs"

  run_capture "$frost_rustc" --edition 2024 "$domain_build_rs" -o "$rustc_dir/build_script"
  [ "$status" -eq 0 ]

  # Verify build.rs fallback, empty, CRLF, non-UTF-8, and invalid identifier rejection.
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

  for bad_entry in "alpha beta" 'alpha\nbeta' 'alpha"beta' "alpha-beta"; do
    run_capture env FROST_COMPILE_FAIL_EXPECTED_PROBES="$bad_entry" "$rustc_dir/build_script"
    [ "$status" -ne 0 ]
    [[ "$stderr_text" == *'must match ^[A-Za-z0-9_]+$'* ]]
  done

  cat >"$rustc_dir/nested/external_mod.rs" <<'RUST'
#[cfg(frost_compile_fail_probe = "path_probe")]
pub fn p_path() {}
RUST

  cat >"$rustc_dir/nested/included_part.rs" <<'RUST'
#[cfg(frost_compile_fail_probe = "include_probe")]
pub fn p_include() {}
RUST

  cat >"$rustc_dir/src/new_probe.rs" <<'RUST'
#[cfg(frost_compile_fail_probe = "missed")]
pub fn p_missed() {}
RUST

  open_25="/* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /* /*"
  close_25="*/ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */ */"
  cat >"$rustc_dir/src/lib.rs" <<RUST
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

#[path = "../nested/external_mod.rs"]
pub mod ext;

include!("../nested/included_part.rs");

pub fn non_cfg_binding() -> &'static str {
    let frost_compile_fail_probe = "not_a_cfg_probe";
    frost_compile_fail_probe
}
RUST

  base_probes=$'after_depth25\na\nb\nraw_probe\npath_probe\ninclude_probe'
  full_probes=$'after_depth25\na\nb\nraw_probe\npath_probe\ninclude_probe\nmissed'

  # (a) Unlinked src/new_probe.rs (no `mod new_probe;`): dep-info inventory rejects exact path.
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "$base_probes" set
  run_capture "$frost_rustc" --edition 2024 --crate-type lib \
    "${check_cfg_args[@]}" \
    --emit="metadata=$rustc_dir/unlinked.rmeta,dep-info=$rustc_dir/unlinked.d" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -eq 0 ]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$rustc_dir/src" "$rustc_dir/unlinked.d"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unlinked Rust source file'* ]]
  [[ "$stderr_text" == *'new_probe.rs'* ]]

  # Link src/new_probe.rs into src/lib.rs.
  printf '\npub mod new_probe;\n' >>"$rustc_dir/src/lib.rs"

  # (b) Linked src/new_probe.rs with `missed` omitted from real build.rs allowlist:
  #     rustc MUST fail with JSON error-level unexpected_cfgs naming `missed`
  #     (proving build.rs does not emit any stray values(any()) on nonempty schedules).
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "$base_probes" set
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --error-format=json \
    "${check_cfg_args[@]}" \
    --emit="metadata=$rustc_dir/missing.rmeta" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -ne 0 ]
  "${JQ:-jq}" -es '[ .[] | select(.level == "error" and (.code.code // "") == "unexpected_cfgs" and (.message | contains("missed"))) ] | length > 0' \
    <"$stderr_file" >/dev/null

  # (c) Linked src/new_probe.rs with `missed` included in real build.rs allowlist:
  #     BOTH rustc and dep-info source inventory MUST pass.
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "$full_probes" set
  run_capture "$frost_rustc" --edition 2024 --crate-type lib \
    "${check_cfg_args[@]}" \
    --emit="metadata=$rustc_dir/linked.rmeta,dep-info=$rustc_dir/linked.d" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -eq 0 ]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$rustc_dir/src" "$rustc_dir/linked.d"
  [ "$status" -eq 0 ]
  [ ! -s "$stdout_file" ]
  [ ! -s "$stderr_file" ]

  # Empty allowlist through real build.rs MUST fail closed with unexpected_cfgs.
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "" set
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --error-format=json \
    "${check_cfg_args[@]}" \
    --emit="metadata=$rustc_dir/empty.rmeta" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -ne 0 ]
  "${JQ:-jq}" -es '[ .[] | select(.level == "error" and (.code.code // "") == "unexpected_cfgs") ] | length > 0' \
    <"$stderr_file" >/dev/null

  # Omitting depth-25 probe through real build.rs MUST fail with unexpected_cfgs naming after_depth25.
  no_depth25=$'a\nb\nraw_probe\npath_probe\ninclude_probe\nmissed'
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "$no_depth25" set
  run_capture "$frost_rustc" --edition 2024 --crate-type lib --error-format=json \
    "${check_cfg_args[@]}" \
    --emit="metadata=$rustc_dir/no_d25.rmeta" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -ne 0 ]
  "${JQ:-jq}" -es '[ .[] | select(.level == "error" and (.code.code // "") == "unexpected_cfgs" and (.message | contains("after_depth25"))) ] | length > 0' \
    <"$stderr_file" >/dev/null

  # Test-mode scheduled probe containing an unscheduled nested probe MUST fail under `--test --cfg`.
  cat >>"$rustc_dir/src/lib.rs" <<'RUST'

#[cfg(all(test, frost_compile_fail_probe = "after_depth25"))]
mod hidden_test_probe {
    #[cfg(frost_compile_fail_probe = "hidden_in_test_probe")]
    pub fn sneaked() {}
}
RUST
  collect_build_rs_check_cfg_args "$rustc_dir/build_script" "$full_probes" set
  run_capture "$frost_rustc" --edition 2024 --test --error-format=json \
    "${check_cfg_args[@]}" \
    --cfg 'frost_compile_fail_probe="after_depth25"' \
    --emit="metadata=$rustc_dir/test_mode.rmeta" \
    "$rustc_dir/src/lib.rs"
  [ "$status" -ne 0 ]
  "${JQ:-jq}" -es '[ .[] | select(.level == "error" and (.code.code // "") == "unexpected_cfgs" and (.message | contains("hidden_in_test_probe"))) ] | length > 0' \
    <"$stderr_file" >/dev/null
}

@test "production schedule enforces anti-vacuity gates, dep-info inventory, allowlist env, test-profile veto, and E0080/syntax recursion-limit vetoes" {
  stub_cargo="$BATS_TEST_TMPDIR/prod cargo stub"
  cat >"$stub_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
subcmd=$1
shift
manifest=''
cfg_val=''
dep_out=''
feat_val=''
all_feats=0
no_def_feats=0
is_test_profile=0
while (($# > 0)); do
  case "$1" in
    --manifest-path)
      manifest=$2
      shift 2
      ;;
    --features)
      feat_val=$2
      shift 2
      ;;
    --all-features)
      all_feats=1
      shift
      ;;
    --no-default-features)
      no_def_feats=1
      shift
      ;;
    --profile)
      if [[ $2 == test ]]; then
        is_test_profile=1
      fi
      shift 2
      ;;
    --cfg)
      cfg_val=$2
      shift 2
      ;;
    --emit=dep-info=*)
      dep_out=${1#--emit=dep-info=}
      shift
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
  *profile-downstream/Cargo.toml)
    target="frost_profile_downstream"
    ;;
  *exotic-downstream/Cargo.toml)
    target="frost_exotic_downstream"
    ;;
  *)
    printf 'unexpected manifest %s\n' "$manifest" >&2
    exit 98
    ;;
esac
source_file="${manifest%/Cargo.toml}/src/lib.rs"

if [[ $subcmd == tree ]]; then
  printf 'frost-profile-downstream v0.0.0\n'
  printf 'frost-collections v0.4.0\n'
  printf 'frost-core v0.4.0\n'
  printf 'frost-domain v0.4.0\n'
  tree_key=${feat_val:-default}
  if [[ ${STUB_TREE_OMIT_REQ:-} != "$tree_key" ]]; then
    case "${target}:${tree_key}" in
      frost_profile_downstream:int-set | frost_int_downstream:default) printf 'frost-integer v0.4.0\n' ;;
      frost_profile_downstream:interval) printf 'frost-interval v0.4.0\n' ;;
      frost_int_downstream:roaring-0_12)
        printf 'frost-integer v0.4.0\n'
        printf 'frost-adapters v0.4.0\n'
        ;;
      frost_exotic_downstream:prefix) printf 'frost-trie v0.4.0\n' ;;
      frost_exotic_downstream:mphf) printf 'frost-mphf v0.4.0\n' ;;
      frost_exotic_downstream:succinct) printf 'frost-integer v0.4.0\n' ;;
      frost_exotic_downstream:lpm) printf 'frost-interval v0.4.0\n' ;;
      frost_exotic_downstream:filter) printf 'frost-filter v0.4.0\n' ;;
    esac
  fi
  if [[ -n ${STUB_TREE_LEAK_PKG:-} && ${STUB_TREE_LEAK_FEAT:-$tree_key} == "$tree_key" ]]; then
    if [[ -z ${STUB_TREE_LEAK_TARGET:-} || $STUB_TREE_LEAK_TARGET == "$target" ]]; then
      printf '%s v0.4.0\n' "$STUB_TREE_LEAK_PKG"
    fi
  fi
  exit 0
fi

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
  if [[ -n ${STUB_TEST_LOG:-} ]]; then
    if ((all_feats == 1)); then
      printf '%s:all\n' "$target" >>"$STUB_TEST_LOG"
    elif [[ -n $feat_val ]]; then
      printf '%s:%s\n' "$target" "$feat_val" >>"$STUB_TEST_LOG"
    elif ((no_def_feats == 1)); then
      printf '%s:no-default\n' "$target" >>"$STUB_TEST_LOG"
    else
      printf '%s:default\n' "$target" >>"$STUB_TEST_LOG"
    fi
  fi
  if [[ -n ${STUB_TEST_EXIT:-} && ${STUB_TEST_EXIT:-0} -ne 0 ]]; then
    printf 'simulated positive test failure\n' >&2
    exit "$STUB_TEST_EXIT"
  fi
  exit 0
fi

if [[ $subcmd == rustc ]]; then
  if [[ -n $dep_out ]]; then
    if [[ ${STUB_OMIT_DEP:-0} -eq 1 ]]; then
      printf '%s: Cargo.toml\n' "$dep_out" >"$dep_out"
    else
      printf '%s: src/lib.rs\n' "$dep_out" >"$dep_out"
    fi
    exit 0
  fi

  probe=${cfg_val#frost_compile_fail_probe=\"}
  probe=${probe%\"}
  if [[ $'\n'"$FROST_COMPILE_FAIL_EXPECTED_PROBES"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
    printf 'probe %s missing from FROST_COMPILE_FAIL_EXPECTED_PROBES\n' "$probe" >&2
    exit 99
  fi

  if ((is_test_profile == 1)); then
    if [[ ${STUB_TEST_PROFILE_NO_TARGET:-0} -eq 1 ]]; then
      printf '{"reason":"build-finished","success":false}\n'
      exit 101
    fi
    if [[ ${STUB_INJECT_TEST_UNEXPECTED_CFG:-} == "$probe" ]]; then
      printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value: `hidden_in_test`","spans":[],"children":[]}}\n' \
        "$target"
      exit 101
    fi
    printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"E0433"},"message":"expected probe failure under test profile","spans":[],"children":[]}}\n' \
      "$target"
    printf '{"reason":"build-finished","success":false}\n'
    exit 101
  fi

  if [[ ${STUB_RUSTC_EXIT:-101} -eq 0 ]]; then
    printf 'simulated rustc stderr detail\n' >&2
    exit 0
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
    e0432_*) code_json='{"code":"E0432"}' ;;
    e0603_*) code_json='{"code":"E0603"}' ;;
    e0277_* | decoy_*) code_json='{"code":"E0277"}' ;;
    e0596_*) code_json='{"code":"E0596"}' ;;
    e0119_*) code_json='{"code":"E0119"}' ;;
    e0117_*) code_json='{"code":"E0117"}' ;;
    e0210_*) code_json='{"code":"E0210"}' ;;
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

  msg='__private sealed BimapSideBuild BorrowedBimapSide Inline Hashed FrozenSet fallible freeze plan cannot be sent between threads safely SetProfile<LocalKey> sealed::SetProfile sealed::MutableSetProfile interval profiles do not provide bags FrozenIntervalTree SnapshotValue interval profiles do not provide bimap sides only traits defined in the current crate must be covered by another type ExtensionalDomain Interval<LocalContinuum> LowerEnd UpperEnd DensityFor Discrete CoveredDomain IntervalKey WordCodec OrderedDomain BoundedCardinality Ranked CoverSpec BoundedSpec is_cover_query bounded_domain! lower bound must be <= upper bound invalid `bounded_domain!` syntax Interval<Instant> OrderId IntKey IntWord'
  # Privacy, Roaring-isolation and snapshot-admission needles.
  msg+=' module `sealed` is private unresolved import `frost::interval::kernel` unresolved import `frost::interval::tree` `buf` in `frost` `roaring` in `backend` RoaringBitmapAdapter cannot be published in `SnapshotStore` is not an audited `Eligible` backend sealed::SnapshotValue sealed::SnapshotBimapSide sealed::Eligible'
  # Exotic LPM firewall, profile-marker and MPHF plan needles.
  msg+=' SetContains<Ipv4Addr> SetContains<Ipv6Addr> ValueRef<Ipv4Addr> ValueRef<Ipv6Addr> is not a set profile is not a map profile unresolved import `frost::mphf::MphfPlan`'
  msg+=' SetContains<u64> BatchContains<u64> SetGet<u64> ValueRef<u64> FrozenSetEngine FrozenMapEngine LookupRef<u64> Entries cannot borrow data in a `&` reference as mutable DerefMut SetInsert SetRemove<u64> MapInsert MapRemove<u64>'
  for module in frost domain traits region read write plan iter prelude adapters backend adaptive mutable \
    profile family bimap concurrent integer interval prefix mphf succinct lpm filter; do
    msg+=" \`__private\` in \`${module}\` \`sealed\` in \`${module}\`"
  done
  for crate in domain buf core stored adapters integer interval concurrent trie mphf filter; do
    msg+=" crate \`frost_${crate}\`"
  done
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

  # 1. Clean baseline exercises all 342 runs / 238 probes / 22 positive / 1 decoy / 4 gates / 4 inventory / 9 dep-graph checks.
  test_log="$BATS_TEST_TMPDIR/prod_test_profiles.log"
  : >"$test_log"
  run_capture env CARGO="$stub_cargo" STUB_TEST_LOG="$test_log" "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 0 ]
  [[ "$(<"$stdout_file")" == *'Verified 342 structured compile-fail probe runs across 238 probes (22 positive sibling test runs + 1 fail-closed wrong-span decoy rejected + 4 unexpected_cfgs anti-vacuity gates + 4 dep-info source-inventory checks + 9 isolated dep-graph checks).'* ]]
  test_log_text=$(<"$test_log")
  for expected_profile in \
    alloc std alloc,jiff-0_2 alloc,time-0_3 alloc,serde-1 alloc,int-set alloc,interval int-set interval \
    arc-swap-1 all; do
    [[ $'\n'"$test_log_text"$'\n' == *$'\n'"frost_profile_downstream:${expected_profile}"$'\n'* ]]
  done
  for expected_profile in default roaring-0_12; do
    [[ $'\n'"$test_log_text"$'\n' == *$'\n'"frost_int_downstream:${expected_profile}"$'\n'* ]]
  done
  for expected_profile in no-default all; do
    [[ $'\n'"$test_log_text"$'\n' == *$'\n'"frost_domain_downstream:${expected_profile}"$'\n'* ]]
  done
  for expected_profile in default prefix mphf succinct lpm filter all; do
    [[ $'\n'"$test_log_text"$'\n' == *$'\n'"frost_exotic_downstream:${expected_profile}"$'\n'* ]]
  done
  positive_run_count=$(wc -l <"$test_log")
  [ "$((positive_run_count))" -eq 22 ]

  # 1b. Isolated dep-graph checks fail closed on leaked frost-stored/frost-buf or missing engine crate.
  run_capture env CARGO="$stub_cargo" STUB_TREE_LEAK_PKG=frost-stored STUB_TREE_LEAK_FEAT=int-set \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly depends on forbidden package frost-stored'* ]]

  run_capture env CARGO="$stub_cargo" STUB_TREE_LEAK_PKG=frost-buf STUB_TREE_LEAK_FEAT=interval \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly depends on forbidden package frost-buf'* ]]

  run_capture env CARGO="$stub_cargo" STUB_TREE_OMIT_REQ=interval \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'missing required package frost-interval'* ]]

  # 1c. Roaring isolation: the `int-set`-only integer fixture fails closed on a
  #     leaked adapter or concurrent package and on a missing engine crate; its
  #     `roaring-0_12` build fails closed when `frost-adapters` is absent.
  for leaked_pkg in frost-adapters frost-stored frost-buf frost-concurrent; do
    run_capture env CARGO="$stub_cargo" STUB_TREE_LEAK_PKG="$leaked_pkg" STUB_TREE_LEAK_FEAT=default \
      "$frost_bash" "$frost_script" "$repo_root"
    [ "$status" -eq 1 ]
    [ ! -s "$stdout_file" ]
    [[ "$stderr_text" == *"isolated frost_int_downstream (default) unexpectedly depends on forbidden package ${leaked_pkg}"* ]]
  done

  run_capture env CARGO="$stub_cargo" STUB_TREE_OMIT_REQ=default \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'isolated frost_int_downstream (default) missing required package frost-integer'* ]]

  run_capture env CARGO="$stub_cargo" STUB_TREE_OMIT_REQ=roaring-0_12 \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'isolated frost_int_downstream (roaring-0_12) missing required package frost-adapters'* ]]

  # 1d. Exotic isolation: each exotic feature alone fails closed on a leaked
  #     stored package or a sibling exotic package, and on its missing engine.
  for leak in prefix:frost-mphf mphf:frost-trie succinct:frost-interval lpm:frost-integer prefix:frost-stored lpm:frost-buf prefix:frost-filter filter:frost-stored filter:frost-mphf; do
    leak_feat=${leak%%:*}
    leaked_pkg=${leak#*:}
    run_capture env CARGO="$stub_cargo" STUB_TREE_LEAK_PKG="$leaked_pkg" STUB_TREE_LEAK_FEAT="$leak_feat" \
      STUB_TREE_LEAK_TARGET=frost_exotic_downstream "$frost_bash" "$frost_script" "$repo_root"
    [ "$status" -eq 1 ]
    [ ! -s "$stdout_file" ]
    [[ "$stderr_text" == *"isolated frost_exotic_downstream (${leak_feat}) unexpectedly depends on forbidden package ${leaked_pkg}"* ]]
  done

  for omitted in prefix:frost-trie mphf:frost-mphf succinct:frost-integer lpm:frost-interval filter:frost-filter; do
    omit_feat=${omitted%%:*}
    run_capture env CARGO="$stub_cargo" STUB_TREE_OMIT_REQ="$omit_feat" \
      "$frost_bash" "$frost_script" "$repo_root"
    [ "$status" -eq 1 ]
    [ ! -s "$stdout_file" ]
    [[ "$stderr_text" == *"isolated frost_exotic_downstream (${omit_feat}) missing required package ${omitted#*:}"* ]]
  done

  # 2. Anti-vacuity gate fails closed if empty allowlist compiles or lacks unexpected_cfgs.
  run_capture env CARGO="$stub_cargo" STUB_GATE_MODE=compile_ok "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unexpectedly compiled with empty allowlist'* ]]

  run_capture env CARGO="$stub_cargo" STUB_GATE_MODE=wrong_err "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]

  # 3. Dep-info source-inventory check fails closed if src/lib.rs is absent from compiler dep-info.
  run_capture env CARGO="$stub_cargo" STUB_OMIT_DEP=1 "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'unlinked Rust source file'* ]]
  [[ "$stderr_text" == *'src/lib.rs'* ]]

  # 4. Both production bounded_domain! probes reject warning-level recursion limit.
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

  # 5. Production schedule vetoes unexpected_cfgs in both lib and test-profile probe runs.
  run_capture env CARGO="$stub_cargo" STUB_INJECT_UNEXPECTED_CFG=e0433_private_path \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'probe e0433_private_path failed grading'* ]]

  run_capture env CARGO="$stub_cargo" STUB_INJECT_TEST_UNEXPECTED_CFG=e0433_private_path \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'emitted unexpected_cfgs under test profile'* ]]

  run_capture env CARGO="$stub_cargo" STUB_TEST_PROFILE_NO_TARGET=1 \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 2 ]
  [ ! -s "$stdout_file" ]
  [[ "$stderr_text" == *'did not contain compiler diagnostics or test artifact for target'* ]]
  [[ "$stderr_text" == *'test-profile unexpected_cfgs check failed'* ]]

  # 6. Positive sibling failure and unexpected negative-probe compilation fail closed.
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
