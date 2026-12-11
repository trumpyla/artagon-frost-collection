#!/usr/bin/env bash
# Bare-metal `#![no_std]` `#![forbid(unsafe_code)]` executable link verifier
# invoked by `make embedded`.
#
# Discovers the compiler-mangled `#[panic_handler]` (`rust_begin_unwind`) entry
# symbol from the compiled object(s), proves `--fatal-warnings` rejects a
# missing entry symbol with the expected linker diagnostic, links with
# `-e<entry>` and default `--gc-sections`, and checks the linked ELF with
# bundled `llvm-readobj` and `llvm-nm` for an entry address matching the exact
# panic-handler symbol (accounting for the Thumb state bit), exact retained
# demangled probe functions in `.text`, and zero undefined symbols.
set -euo pipefail
export LC_ALL=C
export CARGO_INCREMENTAL=0

usage() {
  printf 'usage: %s <target> <feature> <expected-probe-fn>\n' "$0" >&2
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

# Step 1: compile embedded_link with `-C codegen-units=1` and `--emit=obj`
# and discover the unique compiler-mangled `#[panic_handler]` symbol across
# emitted object file(s) (rustc writes both `<hash>.o` and `<hash>.*.rcgu.o`).
"$CARGO" rustc \
  --manifest-path "$MANIFEST" \
  --target-dir "$TARGET_DIR" \
  --bin embedded_link \
  --locked \
  --no-default-features \
  --features "$feature" \
  --target "$target" \
  -- --emit=obj -C codegen-units=1 -C panic=abort

obj_files=()
if [[ -d $deps_dir ]]; then
  for f in "$deps_dir"/embedded_link-*.o; do
    if [[ -f $f ]]; then
      obj_files+=("$f")
    fi
  done
fi

if ((${#obj_files[@]} < 1)); then
  printf 'error: expected at least 1 embedded_link object in %s, found 0\n' "$deps_dir" >&2
  exit 1
fi

obj_nm_out=$("$LLVM_NM" --defined-only "${obj_files[@]}")
entry_syms=()
while IFS= read -r sym; do
  if [[ -n $sym ]]; then
    entry_syms+=("$sym")
  fi
done < <(awk '$2 ~ /^[Tt]$/ && $3 ~ /rust_begin_unwind$/ { print $3 }' <<<"$obj_nm_out" | sort -u)

if ((${#entry_syms[@]} != 1)); then
  printf 'error: expected 1 unique defined rust_begin_unwind text symbol across %d object(s) in %s, found %d\n' \
    "${#obj_files[@]}" "$deps_dir" "${#entry_syms[@]}" >&2
  exit 1
fi
entry_sym=${entry_syms[0]}

# Step 2: fail-closed negative control — a deliberately absent entry symbol
# must fail specifically with rust-lld's missing-entry diagnostic under
# `--fatal-warnings` (unrelated Cargo/manifest errors must fail the gate).
decoy_sym="__frost_nonexistent_entry_decoy"
rm -f "$elf_path"
set +e
decoy_out=$("$CARGO" rustc \
  --manifest-path "$MANIFEST" \
  --target-dir "$TARGET_DIR" \
  --bin embedded_link \
  --locked \
  --no-default-features \
  --features "$feature" \
  --target "$target" \
  -- -C codegen-units=1 -C panic=abort -C link-arg=--fatal-warnings -C link-arg="-e${decoy_sym}" 2>&1)
decoy_rc=$?
set -e

if ((decoy_rc == 0)); then
  printf 'error: missing-entry negative control unexpectedly linked for target=%s feature=%s\n' "$target" "$feature" >&2
  exit 1
fi
if ! awk -v sym="$decoy_sym" '
  {
    idx = index($0, "error: cannot find entry symbol ")
    if (idx > 0) {
      rest = substr($0, idx + length("error: cannot find entry symbol "))
      sub(/^[[:space:]]+/, "", rest)
      semi = index(rest, ";")
      if (semi > 0) {
        rest = substr(rest, 1, semi - 1)
      }
      sub(/[[:space:]]+$/, "", rest)
      if (rest == sym) {
        found = 1
        exit 0
      }
    }
  }
  END { exit(found ? 0 : 1) }
' <<<"$decoy_out"; then
  printf 'error: missing-entry negative control failed for unexpected reason (exit %d):\n%s\n' "$decoy_rc" "$decoy_out" >&2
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
  -- -C codegen-units=1 -C panic=abort -C link-arg=--fatal-warnings -C link-arg="-e${entry_sym}"

if [[ ! -f $elf_path ]]; then
  printf 'error: expected linked ELF binary missing at %s\n' "$elf_path" >&2
  exit 1
fi

# Step 4: verify ELF entry address is nonzero and matches the exact linked
# address of `${entry_sym}` (accounting for ARM Thumb state bit 0).
entry_addr=$("$LLVM_READOBJ" --file-headers "$elf_path" | awk '/^[[:space:]]*Entry:[[:space:]]*/ { print $2; exit }')
if [[ ! $entry_addr =~ ^0x[0-9a-fA-F]+$ || $entry_addr =~ ^0x0+$ ]]; then
  printf 'error: linked ELF %s has invalid or zero entry address (%s)\n' "$elf_path" "${entry_addr:-missing}" >&2
  exit 1
fi

defined_mangled=$("$LLVM_NM" --defined-only "$elf_path")
entry_sym_addrs=()
while IFS= read -r addr; do
  if [[ -n $addr ]]; then
    entry_sym_addrs+=("$addr")
  fi
done < <(awk -v target_sym="$entry_sym" '$2 ~ /^[Tt]$/ && $3 == target_sym { print $1 }' <<<"$defined_mangled")

if ((${#entry_sym_addrs[@]} != 1)); then
  printf 'error: linked ELF %s expected 1 .text definition of entry symbol %s, found %d\n' \
    "$elf_path" "$entry_sym" "${#entry_sym_addrs[@]}" >&2
  exit 1
fi
sym_hex=${entry_sym_addrs[0]}
if [[ ! $sym_hex =~ ^[0-9a-fA-F]+$ ]]; then
  printf 'error: linked ELF %s has non-hex address %s for %s\n' "$elf_path" "$sym_hex" "$entry_sym" >&2
  exit 1
fi

entry_val=$((16#${entry_addr#0x}))
sym_val=$((16#${sym_hex}))
entry_code=$((entry_val & ~1))
sym_code=$((sym_val & ~1))
if ((entry_code != sym_code)); then
  printf 'error: linked ELF %s entry address mismatch: header Entry=%s (code 0x%x) does not match %s at 0x%s (code 0x%x)\n' \
    "$elf_path" "$entry_addr" "$entry_code" "$entry_sym" "$sym_hex" "$sym_code" >&2
  exit 1
fi

# Step 5: verify GC retained the exact fully qualified demangled core and
# backend probe functions in `.text` (rejecting lookalike names and nested items;
# pinned rustc 1.99.1 emits bare v0-style demangled paths without legacy ::h*).
defined_demangled=$("$LLVM_NM" --defined-only --demangle "$elf_path")

has_exact_demangled_fn() {
  local fq_fn=$1
  awk -v fq="$fq_fn" '
    $2 ~ /^[Tt]$/ {
      sym = $3
      for (i = 4; i <= NF; i++) sym = sym " " $i
      if (sym == fq) {
        found = 1
        exit 0
      }
    }
    END { exit(found ? 0 : 1) }
  ' <<<"$defined_demangled"
}

if ! has_exact_demangled_fn "frost_profile_downstream::probe_core_w2_views"; then
  printf 'error: linked ELF %s missing exact .text symbol frost_profile_downstream::probe_core_w2_views\n' "$elf_path" >&2
  exit 1
fi

if ! has_exact_demangled_fn "frost_profile_downstream::${expected_probe}"; then
  printf 'error: linked ELF %s missing exact .text symbol frost_profile_downstream::%s\n' "$elf_path" "$expected_probe" >&2
  exit 1
fi

# Step 6: verify zero undefined symbols remain in the linked ELF.
undef_syms=$("$LLVM_NM" --undefined-only "$elf_path" | awk 'NF > 0 { print }')
if [[ -n $undef_syms ]]; then
  printf 'error: linked ELF %s contains unresolved symbols:\n%s\n' "$elf_path" "$undef_syms" >&2
  exit 1
fi

printf 'verified embedded link: target=%s feature=%s entry=%s addr=%s retained=frost_profile_downstream::%s undefined=0\n' \
  "$target" "$feature" "$entry_sym" "$entry_addr" "$expected_probe"
