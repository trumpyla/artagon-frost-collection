#!/usr/bin/env bats

setup() {
  # Always reset ownership state so caller-inherited env vars are never deleted.
  frost_kache_tmp=""
  frost_kache_owned=0
}

teardown() {
  if ((frost_kache_owned == 1)) \
    && [[ -n $frost_kache_tmp && $frost_kache_tmp == /tmp/fk.* && -d $frost_kache_tmp ]]; then
    local kache_cmd=${KACHE:-kache}
    if command -v "$kache_cmd" >/dev/null 2>&1; then
      KACHE_CACHE_DIR="$frost_kache_tmp/c" \
        KACHE_RUNTIME_DIR="$frost_kache_tmp/r" \
        KACHE_CONFIG="$frost_kache_tmp/kache.toml" \
        KACHE_HOST_CONFIG='' \
        KACHE_LOCAL_ONLY=1 \
        "$kache_cmd" daemon stop >/dev/null 2>&1 || true
    fi
    rm -rf -- "$frost_kache_tmp"
  fi
}

require_live_tool() {
  local tool=$1 label=$2
  if ! command -v "$tool" >/dev/null 2>&1; then
    if [[ ${FROST_REQUIRE_KACHE_TEST:-0} == 1 ]]; then
      printf 'error: %s is required when FROST_REQUIRE_KACHE_TEST=1\n' "$label" >&2
      return 1
    fi
    skip "$label is not installed"
  fi
}

@test "cached builds use the shared host kache store without creating per-worktree .frost-kache" {
  mkdir -p "$BATS_TEST_TMPDIR/frost/scripts" "$BATS_TEST_TMPDIR/frost/bin"
  local root
  root=$(cd "$BATS_TEST_TMPDIR/frost" && pwd -P)
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-build.sh" "$root/scripts/"
  ln -s /usr/bin/false "$root/bin/kache"
  cat >"$root/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -eu
root=$(pwd -P)
[[ $RUSTC_WRAPPER == "$root/bin/kache" ]]
[[ $KACHE_LOCAL_ONLY == 1 ]]
[[ -z ${KACHE_DISABLED+x} ]]
[[ -z ${KACHE_CACHE_DIR+x} ]]
[[ -z ${KACHE_RUNTIME_DIR+x} ]]
[[ -z ${KACHE_CONFIG+x} ]]
[[ ! -e "$root/.frost-kache" ]]
[[ $* == *'--lib -p frost-collections --features int-set'* ]]
STUB
  chmod +x "$root/bin/cargo"
  run env -u KACHE_CACHE_DIR -u KACHE_RUNTIME_DIR -u KACHE_CONFIG -u KACHE_LOCAL_ONLY -u CARGO_TARGET_DIR \
    PATH="$root/bin:$PATH" CARGO="$root/bin/cargo" KACHE="$root/bin/kache" KACHE_DISABLED=1 \
    "${FROST_TEST_BASH:-bash}" "$root/scripts/kache-build.sh" build
  [ "$status" -eq 0 ]
}

@test "cached catalog builds preserve caller kache settings and default to CATALOG_TARGET_DIR" {
  mkdir -p "$BATS_TEST_TMPDIR/frost/scripts" "$BATS_TEST_TMPDIR/frost/bin" "$BATS_TEST_TMPDIR/shared-kache"
  local root custom_store
  root=$(cd "$BATS_TEST_TMPDIR/frost" && pwd -P)
  custom_store=$(cd "$BATS_TEST_TMPDIR/shared-kache" && pwd -P)
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-build.sh" "$root/scripts/"
  ln -s /usr/bin/false "$root/bin/kache"
  cat >"$root/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -eu
root=$(pwd -P)
[[ $RUSTC_WRAPPER == "$root/bin/kache" ]]
[[ $KACHE_LOCAL_ONLY == 0 ]]
[[ $KACHE_CACHE_DIR == "$EXPECTED_STORE" ]]
[[ $* == *'--manifest-path verification/catalog/Cargo.toml'* ]]
[[ $* == *"--target-dir $root/target/catalog"* ]]
STUB
  chmod +x "$root/bin/cargo"
  run env -u CARGO_TARGET_DIR -u CATALOG_TARGET_DIR \
    EXPECTED_STORE="$custom_store" KACHE_CACHE_DIR="$custom_store" KACHE_LOCAL_ONLY=0 \
    FROST_BUILD_WORKLOAD=catalog PATH="$root/bin:$PATH" CARGO="$root/bin/cargo" KACHE="$root/bin/kache" \
    "${FROST_TEST_BASH:-bash}" "$root/scripts/kache-build.sh" build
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
  PATH="$root/bin:$PATH" KACHE="$root/bin/kache" run "${FROST_TEST_BASH:-bash}" "$root/scripts/kache-build.sh" bench
  [ "$status" -ne 0 ]
  [[ "$output" == *'Cannot acquire the benchmark guard'* ]]
  [ -f "$guard/pid-owner" ]
  [ "$(ls -A "$root/target/kache-bench")" = active ]
}

@test "teardown preserves caller-inherited frost_kache_tmp and FROST_REQUIRE_KACHE_TEST=1 fails when kache is absent (H7, M13)" {
  local inherited="$BATS_TEST_TMPDIR/caller-owned"
  mkdir -p "$inherited"
  printf 'preserve\n' >"$inherited/marker"

  # Stub run with inherited frost_kache_tmp must never delete caller directory.
  run env frost_kache_tmp="$inherited" \
    bats --filter 'cached builds use the shared host kache store' "$BATS_TEST_FILENAME"
  [ "$status" -eq 0 ]
  [ -f "$inherited/marker" ]

  # Early-skipped live test with inherited frost_kache_tmp must also preserve caller directory.
  run env frost_kache_tmp="$inherited" FROST_REQUIRE_KACHE_TEST=0 KACHE="$BATS_TEST_TMPDIR/missing-kache" \
    bats --filter 'live kache reuses' "$BATS_TEST_FILENAME"
  [ "$status" -eq 0 ]
  [[ "$output" == *'skip'* ]]
  [ -f "$inherited/marker" ]

  # When FROST_REQUIRE_KACHE_TEST=1, a missing kache binary must fail instead of skipping.
  run env frost_kache_tmp="$inherited" FROST_REQUIRE_KACHE_TEST=1 KACHE="$BATS_TEST_TMPDIR/missing-kache" \
    bats --filter 'live kache reuses' "$BATS_TEST_FILENAME"
  [ "$status" -ne 0 ]
  [[ "$output" == *'kache is required when FROST_REQUIRE_KACHE_TEST=1'* ]]
  [ -f "$inherited/marker" ]
}

@test "live kache reuses cached artifacts across linked git worktrees without creating .frost-kache (M13)" {
  local kache_cmd=${KACHE:-kache}
  require_live_tool "$kache_cmd" kache
  require_live_tool cargo cargo
  require_live_tool jq jq
  require_live_tool git git
  local kache_bin
  kache_bin=$(command -v "$kache_cmd")

  # Keep the runtime socket path under macOS's 104-byte AF_UNIX sun_path limit.
  frost_kache_tmp=$(mktemp -d /tmp/fk.XXXXXX)
  frost_kache_owned=1
  local store="$frost_kache_tmp/c"
  local runtime="$frost_kache_tmp/r"
  local log_file="$frost_kache_tmp/kache.log"
  local config="$frost_kache_tmp/kache.toml"
  local events="$runtime/events.jsonl"
  mkdir -p "$store" "$runtime"
  cp "$BATS_TEST_DIRNAME/../../.config/kache.toml" "$config"

  # Create a real git repository and two linked git worktrees at the same commit.
  local origin="$BATS_TEST_TMPDIR/origin-repo"
  local wt1="$BATS_TEST_TMPDIR/wt-alpha"
  local wt2="$BATS_TEST_TMPDIR/wt-beta"
  mkdir -p "$origin/scripts" "$origin/src"
  cp "$BATS_TEST_DIRNAME/../../scripts/kache-build.sh" "$origin/scripts/"
  cat >"$origin/Cargo.toml" <<'EOF'
[package]
name = "frost-collections"
version = "0.0.0"
edition = "2024"

[features]
int-set = []
EOF
  cat >"$origin/src/lib.rs" <<'EOF'
#[cfg(feature = "int-set")]
pub fn answer() -> u32 {
    42
}
EOF
  run env -u RUSTC_WRAPPER -u RUSTC_WORKSPACE_WRAPPER \
    cargo generate-lockfile --offline --manifest-path "$origin/Cargo.toml"
  [ "$status" -eq 0 ]

  git -C "$origin" init -q
  git -C "$origin" config user.name 'Frost Test'
  git -C "$origin" config user.email 'frost-test@example.invalid'
  git -C "$origin" add Cargo.toml Cargo.lock src/lib.rs scripts/kache-build.sh
  git -C "$origin" commit -q -m 'init kache worktree fixture'

  git -C "$origin" worktree add -q --detach "$wt1" HEAD
  git -C "$origin" worktree add -q --detach "$wt2" HEAD
  [ -f "$wt1/.git" ]
  [ -f "$wt2/.git" ]
  [ "$(git -C "$wt1" rev-parse HEAD)" = "$(git -C "$wt2" rev-parse HEAD)" ]

  # Build 1 (cold) in linked worktree wt1 populates the isolated shared store.
  run env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    CARGO_INCREMENTAL=0 \
    KACHE="$kache_bin" \
    RUSTC_WORKSPACE_WRAPPER='' CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER='' \
    KACHE_CACHE_DIR="$store" KACHE_RUNTIME_DIR="$runtime" \
    KACHE_LOG_FILE_PATH="$log_file" KACHE_CONFIG="$config" \
    KACHE_HOST_CONFIG='' KACHE_LOCAL_ONLY=1 KACHE_DISABLED=1 \
    "${FROST_TEST_BASH:-bash}" "$wt1/scripts/kache-build.sh" build
  [ "$status" -eq 0 ]
  [ ! -e "$wt1/.frost-kache" ]
  [ -s "$wt1/target/debug/libfrost_collections.rlib" ]
  [ -s "$events" ]

  local before miss_key
  before=$(wc -l <"$events")
  miss_key=$(jq -ser '
    [ .[] | select(.result == "miss" and .crate_name == "frost_collections" and (.cache_key | length > 0)) | .cache_key ]
    | if length > 0 then .[0] else error("missing frost_collections cold miss") end
  ' "$events")
  [ -n "$miss_key" ]

  # Build 2 (warm) in linked worktree wt2 with its own target/ must restore frost_collections from cache.
  [ ! -e "$wt2/target" ]
  run env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    CARGO_INCREMENTAL=0 \
    KACHE="$kache_bin" \
    RUSTC_WORKSPACE_WRAPPER='' CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER='' \
    KACHE_CACHE_DIR="$store" KACHE_RUNTIME_DIR="$runtime" \
    KACHE_LOG_FILE_PATH="$log_file" KACHE_CONFIG="$config" \
    KACHE_HOST_CONFIG='' KACHE_LOCAL_ONLY=1 KACHE_DISABLED=1 \
    "${FROST_TEST_BASH:-bash}" "$wt2/scripts/kache-build.sh" build
  [ "$status" -eq 0 ]
  [ ! -e "$wt2/.frost-kache" ]
  [ -s "$wt2/target/debug/libfrost_collections.rlib" ]
  cmp -s "$wt1/target/debug/libfrost_collections.rlib" "$wt2/target/debug/libfrost_collections.rlib"

  tail -n "+$((before + 1))" "$events" >"$BATS_TEST_TMPDIR/wt2.events.jsonl"
  [ -s "$BATS_TEST_TMPDIR/wt2.events.jsonl" ]
  jq -se --arg key "$miss_key" '
    map(select(.result == "local_hit" and .crate_name == "frost_collections" and .cache_key == $key))
    | length > 0
  ' "$BATS_TEST_TMPDIR/wt2.events.jsonl" >/dev/null
}
