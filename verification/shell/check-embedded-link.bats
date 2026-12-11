#!/usr/bin/env bats

setup() {
  frost_el_fixture=""
  frost_el_owned=0
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/check-embedded-link.sh"
  frost_el_fixture="$BATS_TEST_TMPDIR/embedded-link-fixture"
  mkdir -p "$frost_el_fixture/bin" "$frost_el_fixture/target"
  frost_el_owned=1

  cat >"$frost_el_fixture/bin/fake-cargo" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
target=""
target_dir=""
emit_obj=0
has_cgu1=0
has_fatal_warnings=0
entry_arg=""
args=("$@")
i=0
while ((i < ${#args[@]})); do
  a=${args[i]}
  case "$a" in
    --target)
      i=$((i + 1))
      target=${args[i]}
      ;;
    --target-dir)
      i=$((i + 1))
      target_dir=${args[i]}
      ;;
    --emit=obj)
      emit_obj=1
      ;;
    codegen-units=1)
      has_cgu1=1
      ;;
    link-arg=--fatal-warnings)
      has_fatal_warnings=1
      ;;
    link-arg=-e*)
      entry_arg=${a#link-arg=-e}
      ;;
  esac
  i=$((i + 1))
done
if ((has_cgu1 != 1)); then
  printf 'fake-cargo: missing -C codegen-units=1\n' >&2
  exit 99
fi
mkdir -p "$target_dir/$target/debug/deps"
if ((emit_obj == 1)); then
  if [[ ${MOCK_ZERO_OBJS:-0} == "1" ]]; then
    exit 0
  fi
  # Mirror real rustc behavior: emit both <hash>.o and <hash>.*.rcgu.o
  printf 'fake-obj\n' >"$target_dir/$target/debug/deps/embedded_link-deadbeef.o"
  printf 'fake-rcgu\n' >"$target_dir/$target/debug/deps/embedded_link-deadbeef.embedded_link.1234-cgu.0.rcgu.o"
  exit 0
fi
if [[ $entry_arg == "__frost_nonexistent_entry_decoy" ]]; then
  if [[ ${MOCK_DECOY_UNRELATED_FAIL:-0} == "1" ]]; then
    printf 'error: manifest path does not exist\n' >&2
    exit 101
  fi
  if [[ ${MOCK_DECOY_SPLIT_ECHO:-0} == "1" ]]; then
    printf 'link arguments: -e__frost_nonexistent_entry_decoy\n' >&2
    printf 'rust-lld: error: cannot find entry symbol _start; not setting start address\n' >&2
    exit 101
  fi
  if [[ ${MOCK_DECOY_DOT_COLD:-0} == "1" ]]; then
    printf 'rust-lld: error: cannot find entry symbol __frost_nonexistent_entry_decoy.cold; not setting start address\n' >&2
    exit 101
  fi
  if [[ ${MOCK_DECOY_WARN_THEN_UNDEF:-0} == "1" ]]; then
    printf 'rust-lld: warning: cannot find entry symbol __frost_nonexistent_entry_decoy; not setting start address\n' >&2
    printf 'rust-lld: error: undefined symbol: __aeabi_uldivmod\n' >&2
    exit 101
  fi
  if [[ ${MOCK_ALLOW_DECOY:-0} == "1" || $has_fatal_warnings != "1" ]]; then
    printf 'fake-decoy-elf\n' >"$target_dir/$target/debug/embedded_link"
    exit 0
  fi
  printf 'rust-lld: error: cannot find entry symbol __frost_nonexistent_entry_decoy; not setting start address\n' >&2
  exit 1
fi
if ((has_fatal_warnings != 1)); then
  printf 'fake-cargo: missing --fatal-warnings on positive link\n' >&2
  exit 98
fi
printf 'fake-elf:%s\n' "$entry_arg" >"$target_dir/$target/debug/embedded_link"
SH
  chmod +x "$frost_el_fixture/bin/fake-cargo"

  cat >"$frost_el_fixture/bin/fake-llvm-nm" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mode=""
demangle=0
files=()
for a in "$@"; do
  case "$a" in
    --defined-only | --undefined-only) mode=$a ;;
    --demangle | -C) demangle=1 ;;
    *) files+=("$a") ;;
  esac
done
if [[ $mode == "--undefined-only" ]]; then
  if [[ -n ${MOCK_UNDEF_SYMS:-} ]]; then
    printf '%s\n' "$MOCK_UNDEF_SYMS"
  fi
  exit 0
fi
if [[ ${files[0]} == *.o ]]; then
  idx=0
  for obj in "${files[@]}"; do
    idx=$((idx + 1))
    if [[ ${MOCK_OBJ_NM_FAIL_SECOND:-0} == "1" && $idx -ge 2 ]]; then
      printf 'llvm-nm: error: %s: unreadable object file\n' "$obj" >&2
      exit 1
    fi
    if [[ ${MOCK_MISSING_OBJ_ENTRY:-0} == "1" ]]; then
      printf '00000000 t _RNvCs1234_foo\n'
    elif [[ ${MOCK_TWO_OBJ_ENTRIES:-0} == "1" ]]; then
      printf '00000018 T _RNvCs1111_7___rustc17rust_begin_unwind\n'
      printf '00000040 T _RNvCs2222_7___rustc17rust_begin_unwind\n'
    else
      printf '00000018 T _RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind\n'
    fi
  done
  exit 0
fi
probe_name=${MOCK_PROBE_NAME:-probe_rapidhash_no_std}
entry_sym_hex=${MOCK_ENTRY_SYM_HEX:-00011018}
if ((demangle == 1)); then
  printf '%s T __rustc::rust_begin_unwind\n' "$entry_sym_hex"
  if [[ ${MOCK_DROP_CORE_PROBE:-0} != "1" ]]; then
    if [[ ${MOCK_LOOKALIKE_CORE:-0} == "1" ]]; then
      printf '00011080 T frost_profile_downstream::probe_core_w2_views_helper\n'
    else
      printf '00011080 T frost_profile_downstream::probe_core_w2_views\n'
    fi
  fi
  if [[ ${MOCK_DROP_PROBE:-0} != "1" ]]; then
    if [[ ${MOCK_LOOKALIKE_PROBE:-0} == "1" ]]; then
      printf '00011120 T frost_profile_downstream::%s_fallback\n' "$probe_name"
    elif [[ ${MOCK_NESTED_H64_PROBE:-0} == "1" ]]; then
      printf '00011120 T frost_profile_downstream::%s::h64\n' "$probe_name"
    else
      printf '00011120 T frost_profile_downstream::%s\n' "$probe_name"
    fi
  fi
else
  printf '%s T _RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind\n' "$entry_sym_hex"
  printf '00011080 T _RNvCsabcd_24frost_profile_downstream19probe_core_w2_views\n'
  printf '00011120 T _RNvCsabcd_24frost_profile_downstream22%s\n' "$probe_name"
fi
SH
  chmod +x "$frost_el_fixture/bin/fake-llvm-nm"

  cat >"$frost_el_fixture/bin/fake-llvm-readobj" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
printf 'ElfHeader {\n'
printf '  Entry: %s\n' "${MOCK_ELF_ENTRY:-0x11019}"
printf '}\n'
SH
  chmod +x "$frost_el_fixture/bin/fake-llvm-readobj"
}

teardown() {
  if ((frost_el_owned == 1)) \
    && [[ -n $frost_el_fixture && $frost_el_fixture == "$BATS_TEST_TMPDIR"/* && -d $frost_el_fixture ]]; then
    rm -rf -- "$frost_el_fixture"
  fi
}

run_checker() {
  local target=${1:-thumbv6m-none-eabi}
  local feat=${2:-rapidhash-4}
  local probe=${3:-probe_rapidhash_no_std}
  CARGO="$frost_el_fixture/bin/fake-cargo" \
    LLVM_NM="$frost_el_fixture/bin/fake-llvm-nm" \
    LLVM_READOBJ="$frost_el_fixture/bin/fake-llvm-readobj" \
    EMBEDDED_LINK_TARGET_DIR="$frost_el_fixture/target" \
    MOCK_PROBE_NAME="$probe" \
    "$frost_bash" "$frost_script" "$target" "$feat" "$probe"
}

@test "check-embedded-link passes across multiple emitted .o/.rcgu.o objects for rapidhash-4 and foldhash-0_2" {
  run run_checker thumbv6m-none-eabi rapidhash-4 probe_rapidhash_no_std
  [ "$status" -eq 0 ]
  [[ $output == *"verified embedded link: target=thumbv6m-none-eabi feature=rapidhash-4 entry=_RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind addr=0x11019 retained=frost_profile_downstream::probe_rapidhash_no_std undefined=0"* ]]

  run run_checker thumbv7em-none-eabihf foldhash-0_2 probe_foldhash_no_std
  [ "$status" -eq 0 ]
  [[ $output == *"verified embedded link: target=thumbv7em-none-eabihf feature=foldhash-0_2 entry=_RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind addr=0x11019 retained=frost_profile_downstream::probe_foldhash_no_std undefined=0"* ]]
}

@test "check-embedded-link fails closed when zero object files are emitted" {
  MOCK_ZERO_OBJS=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"expected at least 1 embedded_link object"* ]]
}

@test "check-embedded-link fails closed when object lacks or duplicates rust_begin_unwind" {
  MOCK_MISSING_OBJ_ENTRY=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"expected 1 unique defined rust_begin_unwind text symbol"* ]]

  MOCK_TWO_OBJ_ENTRIES=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"expected 1 unique defined rust_begin_unwind text symbol"* ]]
}

@test "check-embedded-link fails closed when missing-entry decoy unexpectedly links" {
  MOCK_ALLOW_DECOY=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control unexpectedly linked"* ]]
}

@test "check-embedded-link rejects unrelated Cargo error and split command-echo diagnostic during decoy control" {
  MOCK_DECOY_UNRELATED_FAIL=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control failed for unexpected reason (exit 101)"* ]]
  [[ $output == *"manifest path does not exist"* ]]

  MOCK_DECOY_SPLIT_ECHO=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control failed for unexpected reason (exit 101)"* ]]
  [[ $output == *"cannot find entry symbol _start"* ]]

  MOCK_DECOY_DOT_COLD=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control failed for unexpected reason (exit 101)"* ]]
  [[ $output == *"__frost_nonexistent_entry_decoy.cold"* ]]

  MOCK_DECOY_WARN_THEN_UNDEF=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control failed for unexpected reason (exit 101)"* ]]
  [[ $output == *"undefined symbol: __aeabi_uldivmod"* ]]
}

@test "check-embedded-link fails closed when multi-object llvm-nm scan fails on a second object" {
  MOCK_OBJ_NM_FAIL_SECOND=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"unreadable object file"* ]]
}

@test "check-embedded-link fails closed on zero ELF entry address" {
  MOCK_ELF_ENTRY="0x0" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"invalid or zero entry address"* ]]
}

@test "check-embedded-link fails closed when ELF entry points to wrong function or adjacent odd/even code address" {
  MOCK_ELF_ENTRY="0x11081" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"entry address mismatch"* ]]

  MOCK_ENTRY_SYM_HEX="00011019" MOCK_ELF_ENTRY="0x1101a" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"entry address mismatch"* ]]
}

@test "check-embedded-link fails closed when GC discards core or backend probe" {
  MOCK_DROP_CORE_PROBE=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_core_w2_views"* ]]

  MOCK_DROP_PROBE=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_rapidhash_no_std"* ]]
}

@test "check-embedded-link rejects lookalike and nested ::h64 probe function names" {
  MOCK_LOOKALIKE_CORE=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_core_w2_views"* ]]

  MOCK_LOOKALIKE_PROBE=1 run run_checker thumbv6m-none-eabi rapidhash-4 probe_rapidhash_no_std
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_rapidhash_no_std"* ]]

  MOCK_LOOKALIKE_PROBE=1 run run_checker thumbv7em-none-eabihf foldhash-0_2 probe_foldhash_no_std
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_foldhash_no_std"* ]]

  MOCK_NESTED_H64_PROBE=1 run run_checker thumbv6m-none-eabi rapidhash-4 probe_rapidhash_no_std
  [ "$status" -ne 0 ]
  [[ $output == *"missing exact .text symbol frost_profile_downstream::probe_rapidhash_no_std"* ]]
}

@test "check-embedded-link fails closed when linked ELF leaves undefined symbols" {
  MOCK_UNDEF_SYMS="         U __aeabi_uldivmod" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"contains unresolved symbols"* ]]
}
