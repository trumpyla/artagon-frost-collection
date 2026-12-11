#!/usr/bin/env bash
# Bare-metal `#![no_std]` `#![forbid(unsafe_code)]` executable link verifier
# invoked by `make embedded`.
#
# Discovers the compiler-mangled `#[panic_handler]` (`rust_begin_unwind`) entry
# symbol from the compiled object, proves `--fatal-warnings` rejects a missing
# entry symbol, links with `-e<entry>` and default `--gc-sections`, and checks
# the linked ELF with bundled `llvm-readobj` and `llvm-nm` for a nonzero entry
# address, retained probe symbols in `.text`, and zero undefined symbols.
set -euo pipefail
export LC_ALL=C

usage() {
  printf 'usage: %s <target> <feature> <expected-probe-substr>\n' "$0" >&2
  exit 2
}

if (($# != 3)); then
  usage
fi

target=$1
feature=$2
expected_probe=$3

if [[ -z $target || -z $feature || -z $expected_probe ]]; then
  usage
fi

CARGO=${CARGO:-cargo}
RUSTC=${RUSTC:-rustc}
MANIFEST=${EMBEDDED_LINK_MANIFEST:-crates/frost-collections/verification/profile-downstream/Cargo.toml}
TARGET_DIR=${EMBEDDED_LINK_TARGET_DIR:-target/embedded-link-check}

resolve_llvm_tool() {
  local tool=$1
  local override_var=$2
  local override_val=${!override_var:-}
  if [[ -n $override_val ]]; then
    if [[ ! -x $override_val ]]; then
      printf 'error: %s is not executable: %s\n' "$override_var" "$override_val" >&2
      exit 2
    fi
    printf '%s\n' "$override_val"
    return 0
  fi

  local sysroot host_line host tool_path
  sysroot=$("$RUSTC" --print sysroot)
  host_line=$("$RUSTC" -vV | awk '/^host: / { print $2; exit }')
  host=${host_line:-}
  if [[ -z $sysroot || -z $host ]]; then
    printf 'error: unable to resolve rustc sysroot/host for %s\n' "$tool" >&2
    exit 2
  fi
  tool_path="$sysroot/lib/rustlib/$host/bin/$tool"
  if [[ ! -x $tool_path ]]; then
    printf 'error: missing bundled %s at %s (install rustup component llvm-tools-preview)\n' "$tool" "$tool_path" >&2
    exit 2
  fi
  printf '%s\n' "$tool_path"
}

LLVM_NM=$(resolve_llvm_tool llvm-nm LLVM_NM)
LLVM_READOBJ=$(resolve_llvm_tool llvm-readobj LLVM_READOBJ)

deps_dir="$TARGET_DIR/$target/debug/deps"
elf_path="$TARGET_DIR/$target/debug/embedded_link"

rm -f "$deps_dir"/embedded_link-*.o "$elf_path"

# Step 1: compile embedded_link to an object file and discover the exact
# compiler-mangled `#[panic_handler]` symbol (`*rust_begin_unwind`).
"$CARGO" rustc \
  --manifest-path "$MANIFEST" \
  --target-dir "$TARGET_DIR" \
  --bin embedded_link \
  --locked \
  --no-default-features \
  --features "$feature" \
  --target "$target" \
  -- --emit=obj -C panic=abort

obj_files=()
if [[ -d $deps_dir ]]; then
  for f in "$deps_dir"/embedded_link-*.o; do
    if [[ -f $f ]]; then
      obj_files+=("$f")
    fi
  done
fi

if ((${#obj_files[@]} != 1)); then
  printf 'error: expected 1 embedded_link object in %s, found %d\n' "$deps_dir" "${#obj_files[@]}" >&2
  exit 1
fi
obj_file=${obj_files[0]}

entry_syms=()
while IFS= read -r sym; do
  if [[ -n $sym ]]; then
    entry_syms+=("$sym")
  fi
done < <("$LLVM_NM" --defined-only "$obj_file" | awk '$2 ~ /^[Tt]$/ && $3 ~ /rust_begin_unwind$/ { print $3 }')

if ((${#entry_syms[@]} != 1)); then
  printf 'error: expected 1 defined rust_begin_unwind text symbol in %s, found %d\n' "$obj_file" "${#entry_syms[@]}" >&2
  exit 1
fi
entry_sym=${entry_syms[0]}

# Step 2: fail-closed negative control — a deliberately absent entry symbol
# must fail the link under `--fatal-warnings`.
rm -f "$elf_path"
if "$CARGO" rustc \
  --manifest-path "$MANIFEST" \
  --target-dir "$TARGET_DIR" \
  --bin embedded_link \
  --locked \
  --no-default-features \
  --features "$feature" \
  --target "$target" \
  -- -C panic=abort -C link-arg=--fatal-warnings -C link-arg=-e__frost_nonexistent_entry_decoy >/dev/null 2>&1; then
  printf 'error: missing-entry negative control unexpectedly linked for target=%s feature=%s\n' "$target" "$feature" >&2
  exit 1
fi

# Step 3: positive bare-metal link rooted at the exact panic-handler symbol
# with `--fatal-warnings` and default `--gc-sections` active.
rm -f "$elf_path"
"$CARGO" rustc \
  --manifest-path "$MANIFEST" \
  --target-dir "$TARGET_DIR" \
  --bin embedded_link \
  --locked \
  --no-default-features \
  --features "$feature" \
  --target "$target" \
  -- -C panic=abort -C link-arg=--fatal-warnings -C link-arg="-e${entry_sym}"

if [[ ! -f $elf_path ]]; then
  printf 'error: expected linked ELF binary missing at %s\n' "$elf_path" >&2
  exit 1
fi

# Step 4: verify nonzero ELF entry address.
entry_addr=$("$LLVM_READOBJ" --file-headers "$elf_path" | awk '/^[[:space:]]*Entry:[[:space:]]*/ { print $2; exit }')
if [[ ! $entry_addr =~ ^0x[0-9a-fA-F]+$ || $entry_addr =~ ^0x0+$ ]]; then
  printf 'error: linked ELF %s has invalid or zero entry address (%s)\n' "$elf_path" "${entry_addr:-missing}" >&2
  exit 1
fi

# Step 5: verify GC retained entry, core probe, and backend probe in `.text`.
defined_text=$("$LLVM_NM" --defined-only "$elf_path" | awk '$2 ~ /^[Tt]$/ { print $3 }')

has_exact_symbol() {
  local needle=$1
  local line
  while IFS= read -r line; do
    if [[ $line == "$needle" ]]; then
      return 0
    fi
  done <<<"$defined_text"
  return 1
}

has_substr_symbol() {
  local needle=$1
  local line
  while IFS= read -r line; do
    if [[ $line == *"$needle"* ]]; then
      return 0
    fi
  done <<<"$defined_text"
  return 1
}

if ! has_exact_symbol "$entry_sym"; then
  printf 'error: linked ELF %s does not define entry symbol %s in .text\n' "$elf_path" "$entry_sym" >&2
  exit 1
fi

if ! has_substr_symbol "probe_core_w2_views"; then
  printf 'error: linked ELF %s discarded probe_core_w2_views from .text\n' "$elf_path" >&2
  exit 1
fi

if ! has_substr_symbol "$expected_probe"; then
  printf 'error: linked ELF %s discarded %s from .text\n' "$elf_path" "$expected_probe" >&2
  exit 1
fi

# Step 6: verify zero undefined symbols remain in the linked ELF.
undef_syms=$("$LLVM_NM" --undefined-only "$elf_path" | awk 'NF > 0 { print }')
if [[ -n $undef_syms ]]; then
  printf 'error: linked ELF %s contains unresolved symbols:\n%s\n' "$elf_path" "$undef_syms" >&2
  exit 1
fi

printf 'verified embedded link: target=%s feature=%s entry=%s addr=%s retained=%s undefined=0\n' \
  "$target" "$feature" "$entry_sym" "$entry_addr" "$expected_probe"
