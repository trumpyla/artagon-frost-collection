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
    link-arg=-e*)
      entry_arg=${a#link-arg=-e}
      ;;
  esac
  i=$((i + 1))
done
mkdir -p "$target_dir/$target/debug/deps"
if ((emit_obj == 1)); then
  printf 'fake-obj\n' >"$target_dir/$target/debug/deps/embedded_link-deadbeef.o"
  exit 0
fi
if [[ $entry_arg == "__frost_nonexistent_entry_decoy" ]]; then
  if [[ ${MOCK_ALLOW_DECOY:-0} == "1" ]]; then
    printf 'fake-decoy-elf\n' >"$target_dir/$target/debug/embedded_link"
    exit 0
  fi
  printf 'rust-lld: error: cannot find entry symbol __frost_nonexistent_entry_decoy\n' >&2
  exit 1
fi
printf 'fake-elf:%s\n' "$entry_arg" >"$target_dir/$target/debug/embedded_link"
SH
  chmod +x "$frost_el_fixture/bin/fake-cargo"

  cat >"$frost_el_fixture/bin/fake-llvm-nm" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mode=$1
file=$2
if [[ $mode == "--undefined-only" ]]; then
  if [[ -n ${MOCK_UNDEF_SYMS:-} ]]; then
    printf '%s\n' "$MOCK_UNDEF_SYMS"
  fi
  exit 0
fi
if [[ $file == *.o ]]; then
  if [[ ${MOCK_MISSING_OBJ_ENTRY:-0} == "1" ]]; then
    printf '00000000 t _RNvCs1234_foo\n'
  else
    printf '00000018 T _RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind\n'
  fi
  exit 0
fi
printf '00011018 T _RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind\n'
printf '00011080 T _RNvCsabcd_24frost_profile_downstream19probe_core_w2_views\n'
if [[ ${MOCK_DROP_PROBE:-0} != "1" ]]; then
  printf '00011120 T _RNvCsabcd_24frost_profile_downstream22probe_rapidhash_no_std\n'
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
  CARGO="$frost_el_fixture/bin/fake-cargo" \
    LLVM_NM="$frost_el_fixture/bin/fake-llvm-nm" \
    LLVM_READOBJ="$frost_el_fixture/bin/fake-llvm-readobj" \
    EMBEDDED_LINK_TARGET_DIR="$frost_el_fixture/target" \
    "$frost_bash" "$frost_script" thumbv6m-none-eabi rapidhash-4 probe_rapidhash_no_std
}

@test "check-embedded-link passes when mangled entry, decoy failure, nonzero ELF entry, probes, and zero undefs hold" {
  run run_checker
  [ "$status" -eq 0 ]
  [[ $output == *"verified embedded link: target=thumbv6m-none-eabi feature=rapidhash-4 entry=_RNvCs5fGHjzWXRav_7___rustc17rust_begin_unwind addr=0x11019 retained=probe_rapidhash_no_std undefined=0"* ]]
}

@test "check-embedded-link fails closed when missing-entry decoy unexpectedly links" {
  MOCK_ALLOW_DECOY=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"missing-entry negative control unexpectedly linked"* ]]
}

@test "check-embedded-link fails closed when object lacks rust_begin_unwind entry symbol" {
  MOCK_MISSING_OBJ_ENTRY=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"expected 1 defined rust_begin_unwind text symbol"* ]]
}

@test "check-embedded-link fails closed on zero ELF entry address" {
  MOCK_ELF_ENTRY="0x0" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"invalid or zero entry address"* ]]
}

@test "check-embedded-link fails closed when GC discards the backend probe symbol" {
  MOCK_DROP_PROBE=1 run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"discarded probe_rapidhash_no_std"* ]]
}

@test "check-embedded-link fails closed when linked ELF leaves undefined symbols" {
  MOCK_UNDEF_SYMS="         U __aeabi_uldivmod" run run_checker
  [ "$status" -ne 0 ]
  [[ $output == *"contains unresolved symbols"* ]]
}
