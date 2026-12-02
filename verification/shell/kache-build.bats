#!/usr/bin/env bats

@test "cached builds keep their local store outside Cargo's clean directory" {
  local root="$BATS_TEST_TMPDIR/frost"
  mkdir -p "$root/scripts" "$root/bin"
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-build.sh" "$root/scripts/"
  ln -s /usr/bin/false "$root/bin/kache"
  cat >"$root/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -eu
root=$(pwd -P)
[[ $KACHE_CACHE_DIR == "$root/.frost-kache/store" && -d $KACHE_CACHE_DIR ]]
[[ $KACHE_RUNTIME_DIR == "$root/.frost-kache/state" && -d $KACHE_RUNTIME_DIR ]]
[[ $CARGO_TARGET_DIR == "$root/target/frost-kache/cargo" ]]
STUB
  chmod +x "$root/bin/cargo"
  PATH="$root/bin:$PATH" CARGO="$root/bin/cargo" run "${FROST_TEST_BASH:-bash}" "$root/scripts/kache-build.sh" build
  [ "$status" -eq 0 ]
}

@test "a contending build benchmark preserves the owner's guard and creates no report" {
  local root="$BATS_TEST_TMPDIR/frost"
  local guard="$root/target/kache-bench/active"
  mkdir -p "$root/scripts" "$root/bin" "$guard"
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-build.sh" "$root/scripts/"
  # The guard must reject this invocation before either optional tool runs.
  ln -s /usr/bin/false "$root/bin/hyperfine"
  ln -s /usr/bin/false "$root/bin/kache"
  touch "$guard/pid-owner"
  PATH="$root/bin:$PATH" run "${FROST_TEST_BASH:-bash}" "$root/scripts/kache-build.sh" bench
  [ "$status" -ne 0 ]
  [[ "$output" == *'Cannot acquire the benchmark guard'* ]]
  [ -f "$guard/pid-owner" ]
  [ "$(ls -A "$root/target/kache-bench")" = active ]
}
