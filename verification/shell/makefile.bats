#!/usr/bin/env bats

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_make=${FROST_TEST_MAKE:-make}
  frost_fixture="$BATS_TEST_TMPDIR/project with spaces"
  frost_cargo="$BATS_TEST_TMPDIR/cargo stub"
  mkdir -p "$frost_fixture"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$frost_fixture/Makefile"
  mkdir -p "$frost_fixture/scripts"
  cp "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" "$frost_fixture/scripts/"
  cat >"$frost_fixture/scripts/check-alloc-roster.sh" <<'ROSTER_STUB'
#!/usr/bin/env bash
set -euo pipefail
meta=()
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--" ]; then
    shift
    break
  fi
  meta+=("$1")
  shift
done
printf 'ROSTER' >>"$FROST_TEST_LOG"
if [ "${#meta[@]}" -gt 0 ]; then
  for arg in "${meta[@]}"; do
    printf ' <%s>' "$arg" >>"$FROST_TEST_LOG"
  done
fi
printf '\n' >>"$FROST_TEST_LOG"
"$@"
ROSTER_STUB
  chmod +x "$frost_fixture/scripts/check-alloc-roster.sh"
  export FROST_TEST_RESULT='test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'
  export FROST_TEST_LOG="$BATS_TEST_TMPDIR/calls"
  export FROST_TEST_FAIL_COMMAND=
  unset RUSTDOCFLAGS
  unset RUSTFLAGS
  unset CARGO_TERM_COLOR
  unset FROST_MIRI_SURVEY_CASE
  unset KANI_CRATE
  unset BENCH
  unset BENCH_PKG
  unset BENCH_FILTER
  unset BENCH_TAGS
  unset BENCH_SCALING
  unset BENCH_PROFILE
  unset BENCH_VIZ_INPUT
  unset BENCH_VIZ_CANDIDATE
  unset BENCH_VIZ_ALLOC
  unset BENCH_VIZ_RESULTS
  unset BENCH_VIZ_SVG_DIR
  unset BENCH_VIZ_HTML_DIR
  unset CALLGRIND_BENCH
  unset CHECK_CRITERION_PILOT
  unset COVERAGE_PROFILE
  unset MUTATION_SHARD
  unset BENCH_RUNS_DIR
  unset CRITERION_RUNS_DIR
  unset CRITERION_ROUNDS
  unset CRITERION_OFFLINE
  unset FROST_BENCH_LIST
  unset FROST_BENCH_FILTER
  unset FROST_BENCH_TAGS
  unset FROST_BENCH_SCALING
  unset FROST_BENCH_QUICK
  unset FROST_BENCH_LOCK_DIR
  unset FROST_BENCH_LOCK_HELD
  unset FROST_BENCH_LOCK_HELD_DIR
  unset FROST_BENCH_LOCK_BYPASS
  export FROST_BENCH_LOCK_PATH="$BATS_TEST_TMPDIR/host.lock.d"
  unset RUSTC_WRAPPER
  unset KACHE_DISABLED
  unset FROST_KACHE
  export FROST_TEST_LOG_KACHE=
  mkdir -p "$frost_fixture/crates/member dir/src"
  touch "$frost_fixture/Cargo.toml" "$frost_fixture/Cargo.lock" \
    "$frost_fixture/rust-toolchain.toml" "$frost_fixture/crates/member dir/Cargo.toml" \
    "$frost_fixture/crates/member dir/src/lib.rs" "$frost_fixture/crates/member dir/unlisted.txt"
  export FROST_TEST_TREE=
  export FROST_TEST_TREE_INJECT=
  export FROST_TEST_TREE_INJECT_PROFILE=
  export FROST_TEST_TREE_ANSI_IF_UNSUPPRESSED=
  export FROST_TEST_HARNESS_METADATA=
  export FROST_TEST_PACKAGE_FILES=$'Cargo.toml\nCargo.toml.orig\nCargo.lock\nsrc/lib.rs'
  export FROST_TEST_PACKAGE_FILES_INTERVAL=
  export FROST_TEST_LLVM_COV_VERSION='0.9.3'
  export FROST_TEST_METADATA='{"target_directory":"build area","packages":[{
    "name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[],"alloc":[],"std":[],"advanced":[],
      "concurrent":[],"frameworks":[],"alpha-feature":[],"zeta-feature":[]},
    "targets":[{"name":"frost","kind":["lib"]},
      {"name":"first","kind":["example"]},{"name":"second","kind":["example"]}]
  }]}'
  cat >"$frost_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
{
  printf 'CALL'
  if [[ -n ${FROST_MIRI_SURVEY_CASE:-} ]]; then
    printf ' SHARD=%s' "$FROST_MIRI_SURVEY_CASE"
  fi
  if [[ -n ${RUSTFLAGS:-} ]]; then
    printf ' RUSTFLAGS=%s' "$RUSTFLAGS"
  fi
  if [[ $1 == tree && -n ${CARGO_TERM_COLOR:-} ]]; then
    printf ' COLOR=%s' "$CARGO_TERM_COLOR"
  fi
  if [[ $1 == kani && $2 == --lib ]]; then
    kani_dir=${PWD%/verification/kani}
    printf ' CRATE=%s' "${kani_dir##*/}"
  fi
  if [[ -n ${FROST_TEST_LOG_KACHE:-} ]]; then
    if [[ ${RUSTC_WRAPPER+set} == set ]]; then
      printf ' WRAPPER=%s' "${RUSTC_WRAPPER:-<empty>}"
    else
      printf ' WRAPPER=<unset>'
    fi
    if [[ ${KACHE_DISABLED+set} == set ]]; then
      printf ' KACHE_DISABLED=%s' "${KACHE_DISABLED:-<empty>}"
    else
      printf ' KACHE_DISABLED=<unset>'
    fi
  fi
  printf ' <%s>' "$@"
  printf '\n'
} >>"$FROST_TEST_LOG"
if [[ $1 == "$FROST_TEST_FAIL_COMMAND" ]]; then
  exit 31
fi
if [[ $1 == metadata ]]; then
  has_manifest_path=0
  for argument in "$@"; do
    if [[ $argument == --manifest-path ]]; then
      has_manifest_path=1
      break
    fi
  done
  if [[ $has_manifest_path -eq 1 && -n ${FROST_TEST_HARNESS_METADATA:-} ]]; then
    printf '%s\n' "$FROST_TEST_HARNESS_METADATA"
  else
    printf '%s\n' "$FROST_TEST_METADATA"
  fi
fi
if [[ $1 == package ]]; then
  pkg_name=
  prev=
  for argument in "$@"; do
    if [[ $prev == -p ]]; then
      pkg_name=$argument
      break
    fi
    prev=$argument
  done
  if [[ $pkg_name == frost-interval && -n ${FROST_TEST_PACKAGE_FILES_INTERVAL:-} ]]; then
    printf '%s\n' "$FROST_TEST_PACKAGE_FILES_INTERVAL"
  else
    printf '%s\n' "$FROST_TEST_PACKAGE_FILES"
  fi
fi
if [[ $1 == tree ]]; then
  if [[ -n ${FROST_TEST_TREE:-} ]]; then
    printf '%s\n' "$FROST_TEST_TREE"
  else
    target_pkg='frost-collections'
    profile='default'
    color_never=0
    prev=
    for argument in "$@"; do
      if [[ $prev == -p ]]; then
        target_pkg=$argument
      elif [[ $argument == --no-default-features ]]; then
        profile='bare'
      elif [[ $argument == --all-features ]]; then
        profile='all'
      elif [[ $prev == --features ]]; then
        profile=$argument
      elif [[ $prev == --color && $argument == never ]]; then
        color_never=1
      fi
      prev=$argument
    done
    if [[ $target_pkg == frost-concurrent ]]; then
      profile="concurrent-${profile}"
    elif [[ $target_pkg == frost-core ]]; then
      profile="core-${profile}"
    elif [[ $target_pkg == frost-stored ]]; then
      profile="stored-${profile}"
    elif [[ $target_pkg == frost-domain ]]; then
      profile="domain-${profile}"
    elif [[ $target_pkg == frost-buf ]]; then
      profile="buf-${profile}"
    elif [[ $target_pkg == frost-integer ]]; then
      profile="integer-${profile}"
    elif [[ $target_pkg == frost-interval ]]; then
      profile="interval-${profile}"
    elif [[ $target_pkg == frost-adapters ]]; then
      profile="adapters-${profile}"
    elif [[ $target_pkg == frost-trie ]]; then
      profile="trie-${profile}"
    elif [[ $target_pkg == frost-mphf ]]; then
      profile="mphf-${profile}"
    elif [[ $target_pkg == frost-filter ]]; then
      profile="filter-${profile}"
    fi
    dup_suffix=' (*)'
    if [[ -n ${FROST_TEST_TREE_ANSI_IF_UNSUPPRESSED:-} ]] \
      && [[ ${CARGO_TERM_COLOR:-} != never || $color_never -eq 0 ]]; then
      dup_suffix=$' \033[2m(*)\033[0m'
    elif [[ ${CARGO_TERM_COLOR:-} == always && $color_never -eq 0 ]]; then
      dup_suffix=$' \033[2m(*)\033[0m'
    fi
    case "$profile" in
      bare)
        printf '0frost-collections v0.4.0 (/work/facade) []\n'
        printf '1frost-core v0.4.0 (/work/core) []\n'
        ;;
      domain)
        printf '0frost-collections v0.4.0 (/work/facade) [domain]\n'
        printf '1frost-core v0.4.0 (/work/core) [domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) []\n'
        ;;
      alloc)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,domain]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-stored v0.4.0 (/work/stored) []\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        ;;
      default)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,default,domain,std]\n'
        printf '1frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '3frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [std]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        ;;
      int-set)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,int-set]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-integer v0.4.0 (/work/int) [int-set]\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain]%s\n' "$dup_suffix"
        printf '2roaring v0.12.0 []\n'
        printf '3fearless_simd v1.2.0 [libm]\n'
        printf '4libm v0.2.16 [arch,default]\n'
        ;;
      succinct)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,succinct]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-integer v0.4.0 (/work/int) [succinct]\n'
        ;;
      persistent-int-set)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,persistent-int-set]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-integer v0.4.0 (/work/int) [persistent-int-set]\n'
        ;;
      interval)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,interval]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [interval]\n'
        ;;
      int-set,interval)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,int-set,interval]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-integer v0.4.0 (/work/int) [int-set]\n'
        printf '2roaring v0.12.0 []\n'
        printf '3fearless_simd v1.2.0 [libm]\n'
        printf '4libm v0.2.16 [arch,default]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [int-set,interval]\n'
        ;;
      lpm)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,lpm]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [lpm]\n'
        ;;
      lpm,int-set)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,int-set,lpm]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-integer v0.4.0 (/work/int) [int-set]\n'
        printf '2roaring v0.12.0 []\n'
        printf '3fearless_simd v1.2.0 [libm]\n'
        printf '4libm v0.2.16 [arch,default]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [int-set,lpm]\n'
        ;;
      lpm,ipnet-2)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,ipnet-2,lpm]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [ipnet-2,lpm]\n'
        printf '2ipnet v2.12.3 []\n'
        ;;
      lpm,cidr-0_3)
        printf '0frost-collections v0.4.0 (/work/facade) [cidr-0_3,domain,lpm]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [cidr-0_3,lpm]\n'
        printf '2cidr v0.3.2 [no_unsafe]\n'
        ;;
      prefix)
        printf '0frost-collections v0.4.0 (/work/facade) [prefix]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        printf '1frost-trie v0.4.0 (/work/trie) []\n'
        ;;
      mphf)
        printf '0frost-collections v0.4.0 (/work/facade) [mphf]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        printf '1frost-mphf v0.4.0 (/work/mphf) []\n'
        ;;
      filter)
        printf '0frost-collections v0.4.0 (/work/facade) [filter]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        printf '1frost-filter v0.4.0 (/work/filter) []\n'
        ;;
      jiff-0_2)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,jiff-0_2]\n'
        printf '1frost-core v0.4.0 (/work/core) [domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [jiff-0_2]\n'
        printf '3jiff v0.2.46 []\n'
        printf '4jiff-core v0.1.8 []\n'
        ;;
      time-0_3)
        printf '0frost-collections v0.4.0 (/work/facade) [domain,time-0_3]\n'
        printf '1frost-core v0.4.0 (/work/core) [domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [time-0_3]\n'
        printf '3time v0.3.55 []\n'
        printf '4deranged v0.5.9 [default]\n'
        printf '4num-conv v0.2.2 []\n'
        printf '4powerfmt v0.2.1 []\n'
        printf '4time-core v0.1.9 []\n'
        ;;
      arrayvec-0_7)
        printf '0frost-collections v0.4.0 (/work/facade) [arrayvec-0_7]\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [arrayvec-0_7]\n'
        printf '2arrayvec v0.7.8 []\n'
        printf '2frost-core v0.4.0 (/work/core) []\n'
        ;;
      rapidhash-4)
        printf '0frost-collections v0.4.0 (/work/facade) [rapidhash-4]\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [rapidhash-4]\n'
        printf '2rapidhash v4.4.0 []\n'
        printf '2frost-core v0.4.0 (/work/core) []\n'
        ;;
      foldhash-0_2)
        printf '0frost-collections v0.4.0 (/work/facade) [foldhash-0_2]\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [foldhash-0_2]\n'
        printf '2foldhash v0.2.0 []\n'
        printf '2frost-core v0.4.0 (/work/core) []\n'
        ;;
      imbl-7)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,domain,imbl-7,std]\n'
        printf '1frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '3frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [std]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [alloc,imbl-7,std]\n'
        printf '2imbl v7.0.2 []\n'
        ;;
      rpds-1)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,domain,rpds-1,std]\n'
        printf '1frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '3frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [std]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [alloc,rpds-1,std]\n'
        printf '2rpds v1.2.1 [std]\n'
        ;;
      fst-0_4)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,domain,fst-0_4,std]\n'
        printf '1frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '3frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [std]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [alloc,fst-0_4,std]\n'
        printf '2fst v0.4.7 [default]\n'
        ;;
      roaring-0_12)
        printf '0frost-collections v0.4.0 (/work/facade) [alloc,domain,roaring-0_12,std]\n'
        printf '1frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '2frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '3frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [std]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [alloc,roaring-0_12,std]\n'
        printf '2roaring v0.12.0 [std]\n'
        ;;
      all)
        printf '0frost-collections v0.4.0 (/work/facade) [all]\n'
        printf '1frost-core v0.4.0 (/work/core) [all]%s\n' "$dup_suffix"
        printf '2frost-domain v0.4.0 (/work/domain) [all]\n'
        printf '1frost-stored v0.4.0 (/work/stored) [all]\n'
        printf '2frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-adapters v0.4.0 (/work/adapters) [fst-0_4,roaring-0_12]\n'
        printf '2fst v0.4.7 [default]\n'
        printf '2roaring v0.12.0 [std]\n'
        printf '1frost-integer v0.4.0 (/work/int) [int-set,std]\n'
        printf '2roaring v0.12.0 [std]%s\n' "$dup_suffix"
        printf '1frost-concurrent v0.4.0 (/work/conc) [arc-swap-1]\n'
        printf '1frost-interval v0.4.0 (/work/interval) [cidr-0_3,int-set,interval,ipnet-2,jiff-0_2,lpm,std,time-0_3]\n'
        printf '2cidr v0.3.2 [no_unsafe]\n'
        printf '2ipnet v2.12.3 []\n'
        printf '1frost-trie v0.4.0 (/work/trie) [std]\n'
        printf '1frost-mphf v0.4.0 (/work/mphf) [std]\n'
        printf '1frost-filter v0.4.0 (/work/filter) [std]\n'
        ;;
      concurrent-bare)
        printf '0frost-concurrent v0.4.0 (/work/conc) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,std]\n'
        ;;
      concurrent-all)
        printf '0frost-concurrent v0.4.0 (/work/conc) [alloc,arc-swap-1,crossbeam-skiplist-0_1,dashmap-6,default,scc-3,std]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,std]\n'
        printf '1arc-swap v1.9.4 []\n'
        printf '1dashmap v6.2.1 []\n'
        printf '1scc v3.8.8 []\n'
        printf '1crossbeam-skiplist v0.1.3 [alloc,default,std]\n'
        ;;
      core-all)
        printf '0frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '1frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        ;;
      stored-all)
        printf '0frost-stored v0.4.0 (/work/stored) [alloc,std]\n'
        printf '1frost-buf v0.4.0 (/work/buf) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain,std]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc,std]\n'
        ;;
      domain-bare)
        printf '0frost-domain v0.4.0 (/work/domain) []\n'
        ;;
      buf-bare)
        printf '0frost-buf v0.4.0 (/work/buf) []\n'
        ;;
      integer-int-set)
        printf '0frost-integer v0.4.0 (/work/int) [int-set]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        printf '1roaring v0.12.0 []\n'
        printf '2fearless_simd v1.2.0 [libm]\n'
        printf '3libm v0.2.16 [arch,default]\n'
        ;;
      integer-succinct)
        printf '0frost-integer v0.4.0 (/work/int) [succinct]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        ;;
      integer-persistent-int-set)
        printf '0frost-integer v0.4.0 (/work/int) [persistent-int-set]\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        ;;
      interval-bare)
        printf '0frost-interval v0.4.0 (/work/interval) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc,domain]\n'
        printf '2frost-domain v0.4.0 (/work/domain) [alloc]\n'
        ;;
      adapters-bare)
        printf '0frost-adapters v0.4.0 (/work/adapters) []\n'
        printf '1frost-core v0.4.0 (/work/core) []\n'
        ;;
      trie-bare)
        printf '0frost-trie v0.4.0 (/work/trie) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        ;;
      mphf-bare)
        printf '0frost-mphf v0.4.0 (/work/mphf) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        ;;
      filter-bare)
        printf '0frost-filter v0.4.0 (/work/filter) []\n'
        printf '1frost-core v0.4.0 (/work/core) [alloc]\n'
        ;;
    esac
    if [[ -n ${FROST_TEST_TREE_INJECT:-} ]]; then
      if [[ -z ${FROST_TEST_TREE_INJECT_PROFILE:-} || $profile == "$FROST_TEST_TREE_INJECT_PROFILE" ]]; then
        printf '%s\n' "$FROST_TEST_TREE_INJECT"
      fi
    fi
  fi
fi
if [[ $1 == llvm-cov ]]; then
  if [[ ${2:-} == --version ]]; then
    printf 'cargo-llvm-cov %s\n' "${FROST_TEST_LLVM_COV_VERSION:-0.9.3}"
  else
    prev=
    for argument in "$@"; do
      if [[ $prev == --output-path ]]; then
        printf '{"data":[{"totals":{"lines":{"percent":80.0},"functions":{"percent":75.0},"regions":{"percent":80.0}}}]}\n' >"$argument"
        break
      fi
      prev=$argument
    done
  fi
fi
for argument in "$@"; do
  if [[ $argument == test ]]; then
    printf '%s\n' "$FROST_TEST_RESULT"
    break
  fi
done
STUB
  chmod +x "$frost_cargo"
  frost_bg_pids=()
  frost_bg_pgids=()
}

run_make() {
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" "$@"
}

use_crlf_jq() {
  frost_jq="$BATS_TEST_TMPDIR/jq stub"
  export FROST_TEST_JQ_REAL
  FROST_TEST_JQ_REAL=$(command -v jq)
  cat >"$frost_jq" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
lines=$("$FROST_TEST_JQ_REAL" "$@")
while IFS= read -r line; do
  printf '%s\r\n' "$line"
done <<< "$lines"
STUB
  chmod +x "$frost_jq"
}

teardown() {
  local bg_pgid=''
  local bg_pid=''
  if ((${#frost_bg_pgids[@]} > 0)); then
    for bg_pgid in "${frost_bg_pgids[@]}"; do
      if [[ -n $bg_pgid ]]; then
        kill -KILL -- "-$bg_pgid" 2>/dev/null || true
      fi
    done
  fi
  if ((${#frost_bg_pids[@]} > 0)); then
    for bg_pid in "${frost_bg_pids[@]}"; do
      if [[ -n $bg_pid ]]; then
        kill -KILL "$bg_pid" 2>/dev/null || true
        wait "$bg_pid" 2>/dev/null || true
      fi
    done
  fi
  frost_bg_pgids=()
  frost_bg_pids=()
}

@test "help and dry runs do not execute Cargo or parse metadata" {
  run_make help
  [ "$status" -eq 0 ]
  [ ! -e "$FROST_TEST_LOG" ]
  run_make -n features examples package
  [ "$status" -eq 0 ]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "SOTA targets appear in help and dry runs do not build" {
  run_make help
  [ "$status" -eq 0 ]
  [[ "$output" == *'make bench-sota AB_ROUNDS=3'* ]]
  [[ "$output" == *'make perf-ab AB_ROUNDS=3'* ]]
  [[ "$output" == *'make bench-callgrind CALLGRIND_BENCH='* ]]
  run_make -n bench-sota FROST_BENCH_LIST=1
  [ "$status" -eq 0 ]
  [[ "$output" == *'run --offline --release --locked --manifest-path "verification/sota-comparisons/Cargo.toml"'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "SOTA timing targets reject fewer than three rounds before invoking Cargo" {
  for target in bench-sota perf-ab; do
    for rounds in 2 0002; do
      run_make "$target" "AB_ROUNDS=$rounds"
      [ "$status" -ne 0 ]
      [[ "$output" == *'AB_ROUNDS must be an integer >= 3'* ]]
      [ ! -e "$FROST_TEST_LOG" ]
    done
  done
}

@test "bench-sota forwards the listing and filter settings to its executable" {
  cat >"$frost_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ $1 == run && $FROST_BENCH_LIST == 1 && $FROST_BENCH_FILTER == lpm_map.cold && $AB_ROUNDS == 3 ]]
printf 'case\tlpm_map.cold\tdestructive-with-setup\n'
STUB
  run_make bench-sota AB_ROUNDS=3 FROST_BENCH_LIST=1 FROST_BENCH_FILTER=lpm_map.cold
  [ "$status" -eq 0 ]
  [ "$output" = $'case\tlpm_map.cold\tdestructive-with-setup' ]
}

@test "bench-callgrind fails explicitly for a missing Valgrind executable" {
  run_make bench-callgrind VALGRIND=/nonexistent/valgrind
  [ "$status" -ne 0 ]
  [[ "$output" == *'bench-callgrind requires Valgrind (VALGRIND=/nonexistent/valgrind not found)'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "bench-callgrind runs the selected Cargo artifact with cache simulation" {
  cat >"$frost_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ $* == 'bench --offline --locked --workspace --all-features --no-run --bench ordered_sets --message-format=json' ]]
printf '%s\n' \
  '{"reason":"compiler-artifact","target":{"name":"ordered_sets","kind":["lib"]},"executable":"wrong"}' \
  '{"reason":"compiler-artifact","target":{"name":"ordered_sets","kind":["bench"]},"executable":"build area/ordered_sets"}'
STUB
  valgrind="$BATS_TEST_TMPDIR/valgrind stub"
  cat >"$valgrind" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf '<%s>\n' "$@"
STUB
  chmod +x "$valgrind"
  run_make bench-callgrind "VALGRIND=$valgrind" BENCH=ordered_sets
  [ "$status" -eq 0 ]
  [ "$output" = $'<--tool=callgrind>\n<--cache-sim=yes>\n<--callgrind-out-file=target/callgrind/callgrind.out.%p>\n<build area/ordered_sets>' ]
}

@test "the default is a build and phony targets ignore same-named files" {
  touch "$frost_fixture/all" "$frost_fixture/build"
  run_make
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL <build> <--locked> <--lib> <-p> <frost-collections>' ]
}

@test "metadata failures stop discovery before any verification command" {
  FROST_TEST_FAIL_COMMAND=metadata run_make features
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
  [[ "$(<"$FROST_TEST_LOG")" == 'CALL <metadata>'* ]]
}

@test "invalid JSON fails closed before packaging" {
  FROST_TEST_METADATA='not JSON' run_make package
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "an empty feature matrix fails instead of silently succeeding" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","features":{}}]}' \
    run_make features
  [ "$status" -ne 0 ]
  [[ "$output" == *'no isolated features found'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "isolated features exclude bundles and retain per-feature checks" {
  run_make features
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<clippy> <-p> <frost-collections> <--lib> <--no-default-features> <--features> <alpha-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<test> <-p> <frost-collections> <--no-default-features> <--features> <zeta-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'<--features> <default>'* ]]
}

@test "a failed feature check stops the loop before tests or later features" {
  FROST_TEST_FAIL_COMMAND=clippy run_make features
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" != *'<zeta-feature>'* ]]
}

@test "example discovery runs only examples and propagates execution failure" {
  FROST_TEST_FAIL_COMMAND=run run_make examples
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<run> <-p> <frost-collections> <--example> <first> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'<second>'* ]]
}

@test "package tests run on a scratch copy of the packaged file set" {
  run_make package
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <package> <--list> <--locked> <--allow-dirty> <-p> <frost-collections>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <target/package-check/workspace.'*'/Cargo.toml> <--target-dir> <target/package-check/target> <--workspace> <--all-features> <--locked>'* ]]
  scratch=("$frost_fixture"/target/package-check/workspace.*)
  [ "${#scratch[@]}" -eq 1 ]
  [ -f "${scratch[0]}/Cargo.lock" ]
  [ -f "${scratch[0]}/crates/member dir/src/lib.rs" ]
  [ -f "${scratch[0]}/crates/member dir/Cargo.toml" ]
  [ ! -e "${scratch[0]}/crates/member dir/unlisted.txt" ]
  [ ! -e "${scratch[0]}/crates/member dir/Cargo.lock" ]
}

@test "failed packaging never runs tests on an old extracted package" {
  FROST_TEST_FAIL_COMMAND=package run_make package
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "native Windows jq line endings do not enter feature arguments" {
  use_crlf_jq
  run_make features "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <alpha-feature>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <zeta-feature>'* ]]
}

@test "native Windows jq line endings do not enter example names" {
  use_crlf_jq
  run_make examples "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--example> <first>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--example> <second>'* ]]
}

@test "native Windows jq line endings do not enter package manifest paths" {
  use_crlf_jq
  run_make package "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" != *$'\r'* ]]
  scratch=("$frost_fixture"/target/package-check/workspace.*)
  [ -f "${scratch[0]}/crates/member dir/src/lib.rs" ]
}

@test "catalog-inventory names each bench target relative to its package" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-stored",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "targets":[{"name":"frost_stored","kind":["lib"],
      "src_path":"'"$frost_fixture"'/crates/member dir/src/lib.rs"},
      {"name":"ordered_sets","kind":["bench"],
      "src_path":"'"$frost_fixture"'/crates/member dir/benches/ordered_sets.rs"}]}]}' \
    run_make catalog-inventory
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<bench> <-p> <frost-stored> <--locked> <--all-features> <--bench> <ordered_sets>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<inventory> <benches/ordered_sets.rs> <target/catalog-inventory/ordered_sets.list> <--root> <'"$frost_fixture"'/crates/member dir>'* ]]
}

@test "catalog-inventory accepts native Windows paths from Cargo metadata" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-stored",
    "manifest_path":"D:\\work\\crates\\stored\\Cargo.toml",
    "targets":[{"name":"ordered_sets","kind":["bench"],
      "src_path":"D:\\work\\crates\\stored\\benches\\ordered_sets.rs"}]}]}' \
    run_make catalog-inventory
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<inventory> <benches/ordered_sets.rs> <target/catalog-inventory/ordered_sets.list> <--root>'* ]]
}

@test "catalog-inventory fails when no package has a bench target" {
  run_make catalog-inventory
  [ "$status" -ne 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "integer-ab keeps setup diagnostics out of its CSV stream" {
  bats_require_minimum_version 1.5.0
  frost_harness="$frost_fixture/verification/integer-optimizations/ab-harness"
  mkdir -p "$frost_harness/target/release"
  printf 'printf "prepared baseline fixture\\n"\n' >"$frost_harness/prepare-baseline.sh"
  cat >"$frost_harness/target/release/frost-integer-optimizations-ab" <<'STUB'
#!/usr/bin/env bash
printf 'case,old_min_ns,new_min_ns,old_over_new,old_repr,new_repr\n'
printf 'fixture,2,1,2,Sorted,Sorted\n'
STUB
  chmod +x "$frost_harness/target/release/frost-integer-optimizations-ab"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$frost_cargo" integer-ab
  [ "$status" -eq 0 ]
  [ "$output" = $'case,old_min_ns,new_min_ns,old_over_new,old_repr,new_repr\nfixture,2,1,2,Sorted,Sorted' ]
  # shellcheck disable=SC2154 # set by Bats `run --separate-stderr`
  [[ "$stderr" == *'prepared baseline fixture'* ]]
}

@test "miri-survey executes all 88 shape width policy combinations" {
  run_make miri-survey MIRI_SURVEY_JOBS=1
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 88 ]
  for shape in 0 1 2 3 4 5 6 7 8 9 10; do
    for width in 32 64; do
      for policy in 0 1 2 3; do
        [[ "$(<"$FROST_TEST_LOG")" == *"CALL SHARD=$shape-$width-$policy <+nightly-2026-11-08> <miri> <test>"* ]]
      done
    done
  done
}

@test "a lane that selects tests by name fails when it executes none" {
  export FROST_TEST_RESULT='test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out'
  run_make bounded
  [ "$status" -ne 0 ]
  [[ "$output" == *'a selected test binary executed no test'* ]]
}

@test "the empty-selection guard checks each test binary" {
  frost_two="$BATS_TEST_TMPDIR/two binaries"
  cat >"$frost_two" <<'STUB'
#!/usr/bin/env bash
printf 'test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n'
printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out\n'
STUB
  chmod +x "$frost_two"
  run "$frost_bash" "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" "$frost_two"
  [ "$status" -eq 1 ]
  run "$frost_bash" "$BATS_TEST_DIRNAME/../../scripts/require-tests.sh" --total "$frost_two"
  [ "$status" -eq 0 ]
}

setup_interval_package_fixture() {
  mkdir -p "$frost_fixture/crates/frost-interval/src" "$frost_fixture/crates/frost-interval/tests"
  touch "$frost_fixture/crates/frost-interval/Cargo.toml" \
    "$frost_fixture/crates/frost-interval/src/lib.rs"
  cat >"$frost_fixture/crates/frost-interval/tests/tree.proptest-regressions" <<'SEEDS'
# Saved regression seeds
cc 3ee2eaf488b0dac804b2cc740f19e549ab097448a04cf47ed6e84906d2b2212c # seed 1
cc 12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4 # seed 2
SEEDS
  export FROST_TEST_METADATA='{"target_directory":"build area","packages":[
    {"name":"frost-collections","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
     "features":{"default":["std"],"alloc":[],"std":[]},
     "targets":[{"name":"frost","kind":["lib"]}]},
    {"name":"frost-interval","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-interval/Cargo.toml",
     "features":{"default":["std"],"alloc":[],"std":[]},
     "targets":[{"name":"frost_interval","kind":["lib"]}]}
  ]}'
  export FROST_TEST_PACKAGE_FILES_INTERVAL=$'Cargo.toml\nCargo.toml.orig\nCargo.lock\nsrc/lib.rs\ntests/tree.proptest-regressions'
}

@test "package checks frost-interval retains both saved cc regression seeds" {
  setup_interval_package_fixture
  run_make package
  [ "$status" -eq 0 ]
  scratch=("$frost_fixture"/target/package-check/workspace.*)
  [ -f "${scratch[0]}/crates/frost-interval/tests/tree.proptest-regressions" ]
}

@test "package fails when frost-interval omits tests/tree.proptest-regressions" {
  setup_interval_package_fixture
  FROST_TEST_PACKAGE_FILES_INTERVAL=$'Cargo.toml\nCargo.toml.orig\nsrc/lib.rs' \
    run_make package
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-interval package omits tests/tree.proptest-regressions'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "package fails when the first saved cc seed record is deleted" {
  setup_interval_package_fixture
  cat >"$frost_fixture/crates/frost-interval/tests/tree.proptest-regressions" <<'SEEDS'
# Seed 1 deleted while preserving filename
cc 12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4 # seed 2
SEEDS
  run_make package
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing required seed cc 3ee2eaf488b0dac804b2cc740f19e549ab097448a04cf47ed6e84906d2b2212c'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "package fails when the second saved cc seed record is deleted" {
  setup_interval_package_fixture
  cat >"$frost_fixture/crates/frost-interval/tests/tree.proptest-regressions" <<'SEEDS'
# Seed 2 deleted while preserving filename
cc 3ee2eaf488b0dac804b2cc740f19e549ab097448a04cf47ed6e84906d2b2212c # seed 1
SEEDS
  run_make package
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing required seed cc 12bf46a0325465dfa2a19da46588c249f92b1da24538a9b5e01eb3197852abe4'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "package fails when a package lists a verification path" {
  FROST_TEST_PACKAGE_FILES=$'Cargo.toml\nsrc/lib.rs\nverification/metadata/catalog.json' \
    run_make package
  [ "$status" -ne 0 ]
  [[ "$output" == *'lists forbidden path verification/metadata/catalog.json'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "package fails when a package lists a fuzz path" {
  FROST_TEST_PACKAGE_FILES=$'Cargo.toml\nsrc/lib.rs\nfuzz/fuzz_targets/ordered_set_algebra.rs' \
    run_make package
  [ "$status" -ne 0 ]
  [[ "$output" == *'lists forbidden path fuzz/fuzz_targets/ordered_set_algebra.rs'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <test>'* ]]
}

@test "feature isolation passes across all profiles when closures match roster" {
  run_make feature-isolation
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 41 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <metadata> <--format-version> <1> <--no-deps> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<tree> <--color> <never> <-p> <frost-collections> <-e> <normal,no-proc-macro> <--prefix> <depth> <-f> <{p} [{f}]> <--locked> <--no-default-features>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<tree> <--color> <never> <-p> <frost-collections> <-e> <normal,no-proc-macro> <--prefix> <depth> <-f> <{p} [{f}]> <--locked>'$'\n'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <domain>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <succinct>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <persistent-int-set>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <interval>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <int-set,interval>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,int-set>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,ipnet-2>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,cidr-0_3>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <prefix>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <mphf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <filter>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'<--features> <chrono-0_4>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <jiff-0_2>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <time-0_3>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <arrayvec-0_7>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <rapidhash-4>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <foldhash-0_2>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <imbl-7>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <rpds-1>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <fst-0_4>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <roaring-0_12>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--all-features>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-concurrent>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-core>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-stored>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-domain>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-buf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-integer>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-interval>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-adapters>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-trie>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-mphf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<-p> <frost-filter>'* ]]
}

@test "feature isolation enforces exotic profile boundaries and cidr no_unsafe" {
  FROST_TEST_TREE_INJECT_PROFILE=succinct \
    FROST_TEST_TREE_INJECT='2roaring v0.12.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves roaring under unauthorized parent frost-integer'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=lpm,int-set \
    FROST_TEST_TREE_INJECT='1frost-interval v0.4.0 (/work/interval) [int-set,interval,lpm]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves frost-interval with forbidden feature interval'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=prefix \
    FROST_TEST_TREE_INJECT='1frost-domain v0.4.0 (/work/domain) [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-domain'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=mphf \
    FROST_TEST_TREE_INJECT='1frost-buf v0.4.0 (/work/buf) []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-buf'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=filter \
    FROST_TEST_TREE_INJECT='1frost-domain v0.4.0 (/work/domain) [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-domain'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=lpm,cidr-0_3 \
    FROST_TEST_TREE_INJECT='2cidr v0.3.2 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves cidr without required feature no_unsafe'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=lpm \
    FROST_TEST_TREE_INJECT='2ipnet v2.12.3 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves ipnet under unauthorized parent frost-interval'* ]]
}

@test "feature isolation disables cargo tree color under CARGO_TERM_COLOR=always" {
  CARGO_TERM_COLOR=always FROST_TEST_TREE_ANSI_IF_UNSUPPRESSED=1 run_make feature-isolation
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 41 ]
  tree_lines=0
  while IFS= read -r call_line; do
    if [[ $call_line == *'<tree>'* ]]; then
      [[ "$call_line" == 'CALL COLOR=never <tree> <--color> <never> '* ]]
      tree_lines=$((tree_lines + 1))
    fi
  done <"$FROST_TEST_LOG"
  [ "$tree_lines" -eq 40 ]
  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT=$'1frost-core v0.4.0 (/work/core) [all] \033[2m(*)\033[0m' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'unexpected cargo tree line'* ]]
}

@test "feature isolation fails when bare core, int-set, or concurrent profiles leak engine crates" {
  FROST_TEST_TREE_INJECT_PROFILE=bare \
    FROST_TEST_TREE_INJECT='1frost-buf v0.4.0 (/work/buf) []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-buf'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=int-set \
    FROST_TEST_TREE_INJECT='1frost-buf v0.4.0 (/work/buf) []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-buf'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=jiff-0_2 \
    FROST_TEST_TREE_INJECT='1frost-interval v0.4.0 (/work/interval) []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-interval'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=concurrent-all \
    FROST_TEST_TREE_INJECT='1frost-stored v0.4.0 (/work/stored) [std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-stored'* ]]
}

@test "feature isolation fails when a no-std profile resolves std" {
  FROST_TEST_TREE_INJECT_PROFILE=alloc \
    FROST_TEST_TREE_INJECT='1frost-core v0.4.0 (/work/core) [alloc,std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves frost-core with forbidden feature std'* ]]
}

@test "feature isolation fails when the bare core profile resolves alloc" {
  FROST_TEST_TREE_INJECT_PROFILE=bare \
    FROST_TEST_TREE_INJECT='1frost-core v0.4.0 (/work/core) [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves frost-core with forbidden feature alloc'* ]]
}

@test "feature isolation fails when jiff resolves alloc" {
  FROST_TEST_TREE_INJECT_PROFILE=jiff-0_2 \
    FROST_TEST_TREE_INJECT='3jiff v0.2.46 [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'error: --no-default-features --features jiff-0_2 resolves jiff with forbidden feature alloc'* ]]
  error_lines=0
  while IFS= read -r line; do
    if [[ $line == 'error: '* ]]; then
      error_lines=$((error_lines + 1))
    fi
  done <<<"$output"
  [ "$error_lines" -eq 1 ]
}

@test "feature isolation fails when the core package is not in the tree" {
  FROST_TEST_TREE='0frost-collections v0.4.0 (/work/facade) []' run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'missing required package frost-core'* ]]
}

@test "feature isolation fails when interval profile leaks an unrequested adapter" {
  FROST_TEST_TREE_INJECT_PROFILE=interval \
    FROST_TEST_TREE_INJECT='2roaring v0.12.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves roaring under unauthorized parent frost-interval'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=interval \
    FROST_TEST_TREE_INJECT='1hashbrown v0.17.1 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves unrequested package hashbrown'* ]]
}

@test "feature isolation fails when a seeded comparator crate leaks into production" {
  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1boomphf v0.6.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package boomphf'* ]]
}

@test "feature isolation fails when a hard-excluded crate leaks into production" {
  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1bitvec v1.1.1 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package bitvec'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1chrono v0.4.40 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package chrono'* ]]
}

@test "feature isolation rejects fst and roaring under unauthorized parents or features" {
  FROST_TEST_TREE_INJECT_PROFILE=fst-0_4 \
    FROST_TEST_TREE_INJECT=$'1frost-stored v0.4.0 (/work/stored) [std]\n2fst v0.4.7 [default]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves fst under unauthorized parent frost-stored'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=roaring-0_12 \
    FROST_TEST_TREE_INJECT=$'1frost-core v0.4.0 (/work/core) [alloc,std]\n2roaring v0.12.0 [std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves roaring under unauthorized parent frost-core'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT=$'1frost-adapters v0.4.0 (/work/adapters) [alloc,std]\n2roaring v0.12.0 [std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves roaring under unauthorized parent frost-adapters'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=core-all \
    FROST_TEST_TREE_INJECT='1frost-adapters v0.4.0 (/work/adapters) [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-adapters'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=stored-all \
    FROST_TEST_TREE_INJECT='1frost-adapters v0.4.0 (/work/adapters) [alloc]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-adapters'* ]]
}

@test "feature isolation rejects fst and roaring under isolated imbl-7 profile" {
  FROST_TEST_TREE_INJECT_PROFILE=imbl-7 \
    FROST_TEST_TREE_INJECT='2fst v0.4.7 [default]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves fst under unauthorized parent frost-adapters'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=imbl-7 \
    FROST_TEST_TREE_INJECT=$'1frost-adapters v0.4.0 (/work/adapters) [alloc,fst-0_4,imbl-7,std]\n2fst v0.4.7 [default]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package fst'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=imbl-7 \
    FROST_TEST_TREE_INJECT='2roaring v0.12.0 [std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves roaring under unauthorized parent frost-adapters'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=imbl-7 \
    FROST_TEST_TREE_INJECT=$'1frost-adapters v0.4.0 (/work/adapters) [alloc,imbl-7,roaring-0_12,std]\n2roaring v0.12.0 [std]' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package roaring'* ]]
}

@test "feature forwarding passes under simplified CR-FEAT-4 with fixed-tier markers" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"default":["std"],"alloc":[],"std":["alloc"],"serde-1":["alloc","dep:serde"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"default":["std"],"alloc":[],"std":["frost-core/std"],"jiff-0_2":["dep:jiff"]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],
      "dependencies":[{"name":"frost-core","kind":null,"optional":false}]},
    {"name":"frost-concurrent","features":{"default":["std"],"alloc":[],"std":[],"arc-swap-1":["dep:arc-swap"]},
      "targets":[{"name":"frost_concurrent","kind":["lib"]}],
      "dependencies":[{"name":"frost-core","kind":null,"optional":false}]},
    {"name":"frost-collections","features":{
      "default":["std"],
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core/std","frost-interval?/std","dep:frost-concurrent"],
      "serde-1":["alloc","frost-core/serde-1"],
      "interval":["alloc","dep:frost-interval"],
      "jiff-0_2":["interval","frost-interval/jiff-0_2"],
      "arc-swap-1":["std","frost-concurrent/arc-swap-1"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-interval","kind":null,"optional":true},
        {"name":"frost-concurrent","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -eq 0 ]
  [[ "$output" == *'CR-FEAT-4 feature forwarding verified'* ]]
}

@test "feature forwarding fails when facade drops an internal feature" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"alloc":[],"std":[],"jiff-0_2":["dep:jiff"]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core/std","frost-interval?/std"],
      "interval":["alloc","dep:frost-interval"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-interval","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections does not declare jiff-0_2 of frost-interval'* ]]
}

@test "feature forwarding fails when facade declares a feature as a no-op forward" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"alloc":[],"std":[],"jiff-0_2":["dep:jiff"]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core/std","frost-interval?/std"],
      "interval":["alloc","dep:frost-interval"],
      "jiff-0_2":["interval"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-interval","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections feature jiff-0_2 does not forward to frost-interval'* ]]
}

@test "feature forwarding fails when an internal crate declares a no-op forward" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"],"serde-1":["alloc","dep:serde"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-stored","features":{"alloc":[],"std":["frost-core/std"],"serde-1":["dep:serde"]},
      "targets":[{"name":"frost_stored","kind":["lib"]}],
      "dependencies":[{"name":"frost-core","kind":null,"optional":false}]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc","dep:frost-stored"],
      "std":["alloc","frost-core/std","frost-stored?/std"],
      "serde-1":["alloc","frost-core/serde-1","frost-stored?/serde-1"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-stored","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-stored feature serde-1 does not forward to frost-core'* ]]
}

@test "feature forwarding fails when facade never activates an optional workspace dep" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"alloc":[],"std":[]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core/std","frost-interval?/std"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-interval","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections never activates optional workspace dependency frost-interval'* ]]
}

@test "feature forwarding does not exempt a non-empty fixed-tier marker" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"alloc":["dep:extra"],"std":[]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core/std","frost-interval?/std"],
      "interval":["alloc","dep:frost-interval"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-interval","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections feature alloc does not forward to frost-interval'* ]]
}

@test "feature forwarding rejects weak syntax on an unconditional dependency" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc"],
      "std":["alloc","frost-core?/std"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[{"name":"frost-core","kind":null,"optional":false}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections feature std does not forward to frost-core'* ]]
}

@test "feature forwarding rejects weak-only facade forward when another feature activates the dep" {
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-adapters","features":{"alloc":[],"std":["alloc"],"arrayvec-0_7":["dep:arrayvec"],"fst-0_4":["std","dep:fst"]},
      "targets":[{"name":"frost_adapters","kind":["lib"]}],
      "dependencies":[{"name":"frost-core","kind":null,"optional":false}]},
    {"name":"frost-collections","features":{
      "alloc":["frost-core/alloc","frost-adapters?/alloc"],
      "std":["alloc","frost-core/std","frost-adapters?/std"],
      "arrayvec-0_7":["dep:frost-adapters","frost-adapters/arrayvec-0_7"],
      "fst-0_4":["std","frost-adapters?/fst-0_4"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-adapters","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections feature fst-0_4 only weakly forwards without activating any owning optional dependency'* ]]

  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","features":{"alloc":[],"std":["alloc"]},
      "targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-domain","features":{"alloc":[],"std":["alloc"],"jiff-0_2":["dep:jiff"]},
      "targets":[{"name":"frost_domain","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-interval","features":{"alloc":[],"std":[],"jiff-0_2":["frost-domain/jiff-0_2"]},
      "targets":[{"name":"frost_interval","kind":["lib"]}],
      "dependencies":[{"name":"frost-domain","kind":null,"optional":false}]},
    {"name":"frost-collections","features":{
      "domain":["dep:frost-domain"],
      "alloc":["domain","frost-core/alloc","frost-domain/alloc"],
      "std":["alloc","frost-core/std","frost-domain/std","frost-interval?/std"],
      "interval":["alloc","dep:frost-interval"],
      "jiff-0_2":["frost-domain?/jiff-0_2","frost-interval?/jiff-0_2"]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[
        {"name":"frost-core","kind":null,"optional":false},
        {"name":"frost-domain","kind":null,"optional":true},
        {"name":"frost-interval","kind":null,"optional":true}]}]}' \
    run_make feature-forwarding
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections feature jiff-0_2 only weakly forwards without activating any owning optional dependency'* ]]
}

@test "coverage emits scope metadata and invokes workspace llvm-cov" {
  frost_rustc="$BATS_TEST_TMPDIR/rustc coverage stub"
  cat >"$frost_rustc" <<'STUB'
#!/usr/bin/env bash
printf 'rustc 1.99.1\nrelease: 1.99.1\nhost: aarch64-apple-darwin\n'
STUB
  chmod +x "$frost_rustc"
  RUSTC="$frost_rustc" run_make coverage
  [ "$status" -eq 0 ]
  [ -s "$frost_fixture/target/coverage/scope-metadata.json" ]
  [ -s "$frost_fixture/target/coverage/source-summary.json" ]
  jq -e '.schema == "frost-coverage-scope/v1" and
    .host_target == "aarch64-apple-darwin" and
    .toolchain_version == "1.99.1" and
    .tool_version == "cargo-llvm-cov 0.9.3" and
    .ignore_filename_regex == "(^|/)(tests|benches|examples|verification|fuzz|frost-test-support)/"' \
    "$frost_fixture/target/coverage/scope-metadata.json"
  [[ "$(<"$FROST_TEST_LOG")" == *'<llvm-cov> <--workspace> <--all-features> <--locked> <--json> <--summary-only> <--ignore-filename-regex>'* ]]
}

@test "coverage fails loudly when cargo-llvm-cov is unavailable" {
  FROST_TEST_FAIL_COMMAND=llvm-cov run_make coverage
  [ "$status" -ne 0 ]
  [ ! -e "$frost_fixture/target/coverage/scope-metadata.json" ]
  [ ! -e "$frost_fixture/target/coverage/source-summary.json" ]
}

@test "embedded builds both Cortex-M targets across core domain alloc integer interval exotic and temporal profiles" {
  mkdir -p "$frost_fixture/scripts"
  cat >"$frost_fixture/scripts/check-embedded-link.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'EMBEDDED_LINK <%s> <%s> <%s>\n' "$1" "$2" "$3" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_fixture/scripts/check-embedded-link.sh"
  run_make embedded
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 40 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <domain> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <domain> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <succinct> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <succinct> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <persistent-int-set> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <persistent-int-set> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <rapidhash-4> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <rapidhash-4> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'EMBEDDED_LINK <thumbv6m-none-eabi> <rapidhash-4> <probe_rapidhash_no_std>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'EMBEDDED_LINK <thumbv7em-none-eabihf> <rapidhash-4> <probe_rapidhash_no_std>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'EMBEDDED_LINK <thumbv7em-none-eabihf> <foldhash-0_2> <probe_foldhash_no_std>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <interval> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <interval> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,int-set> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,ipnet-2> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <lpm,cidr-0_3> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <prefix> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <mphf> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<--features> <filter> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'chrono-0_4'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL RUSTFLAGS=--cfg portable_atomic_unsafe_assume_single_core <build> <-p> <frost-collections> <--lib> <--locked> <--no-default-features> <--features> <jiff-0_2> <--target> <thumbv6m-none-eabi>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <build> <-p> <frost-collections> <--lib> <--locked> <--no-default-features> <--features> <jiff-0_2> <--target> <thumbv7em-none-eabihf>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <build> <-p> <frost-collections> <--lib> <--locked> <--no-default-features> <--features> <time-0_3> <--target> <thumbv6m-none-eabi>'* ]]
  rustflags_lines=0
  while IFS= read -r call_line; do
    if [[ $call_line == *'RUSTFLAGS='* ]]; then
      rustflags_lines=$((rustflags_lines + 1))
    fi
  done <"$FROST_TEST_LOG"
  [ "$rustflags_lines" -eq 1 ]
}

@test "semantic-index fails loudly with install hint when ck is absent" {
  run_make semantic-index "CK=$BATS_TEST_TMPDIR/missing-ck"
  [ "$status" -ne 0 ]
  [[ "$output" == *'brew install artagon/aitools/ck'* ]]
}

@test "semantic-index checks ck version before indexing the root" {
  frost_ck="$BATS_TEST_TMPDIR/ck stub"
  cat >"$frost_ck" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'CK <%s>\n' "$*" >>"$FROST_TEST_LOG"
if [[ $1 == --version ]]; then
  printf 'ck 0.8.1\n'
fi
STUB
  chmod +x "$frost_ck"
  run_make semantic-index "CK=$frost_ck"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == $'CK <--version>\nCK <--index .>' ]]
}

@test "tools-check runs ast-grep and reports absent optional ck and qmd" {
  frost_sg="$BATS_TEST_TMPDIR/ast-grep stub"
  cat >"$frost_sg" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'SG <%s>\n' "$*" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_sg"
  run_make tools-check "AST_GREP=$frost_sg" \
    "CK=$BATS_TEST_TMPDIR/missing-ck" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd"
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'SG <test --config sgconfig.yml>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'SG <scan --config sgconfig.yml --inspect summary crates>'* ]]
  [[ "$output" == *'ck: UNAVAILABLE'* ]]
  [[ "$output" == *'qmd: UNAVAILABLE'* ]]
}

run_ast_grep_scan() {
  local workdir=$1
  local ast_grep_bin=$2
  shift 2
  (
    cd "$workdir" || exit 1
    "$ast_grep_bin" scan --config sgconfig.yml --json=compact "$@"
  )
}

@test "ast-grep unsafe-boundary rules exempt only crates/frost-buf/src/buf.rs" {
  bats_require_minimum_version 1.5.0
  frost_ast_grep=${AST_GREP:-ast-grep}
  if ! command -v "$frost_ast_grep" >/dev/null 2>&1; then
    skip "optional ast-grep binary is not installed on this host"
  fi
  sg_fixture="$BATS_TEST_TMPDIR/ast grep boundary"
  mkdir -p "$sg_fixture/verification/ast-grep" "$sg_fixture/crates/frost-buf/src"
  cp "$BATS_TEST_DIRNAME/../../sgconfig.yml" "$sg_fixture/sgconfig.yml"
  cp -R "$BATS_TEST_DIRNAME/../../verification/ast-grep/rules" \
    "$sg_fixture/verification/ast-grep/rules"
  cat >"$sg_fixture/crates/frost-buf/src/buf.rs" <<'RUST'
#[allow(unsafe_code)]
pub fn read_raw(ptr: *const u8) -> u8 {
    unsafe { *ptr }
}
RUST
  cp "$sg_fixture/crates/frost-buf/src/buf.rs" \
    "$sg_fixture/crates/frost-buf/src/sibling.rs"

  run --separate-stderr run_ast_grep_scan "$sg_fixture" "$frost_ast_grep" \
    crates/frost-buf/src/buf.rs
  [ "$status" -eq 0 ]
  printf '%s\n' "$output" | jq -e 'length == 0'

  run --separate-stderr run_ast_grep_scan "$sg_fixture" "$frost_ast_grep" \
    crates/frost-buf/src/sibling.rs
  [ "$status" -ne 0 ]
  printf '%s\n' "$output" | jq -e '
    (map(.ruleId) | sort) == ["rust-allow-unsafe-code-scope", "rust-unsafe-block-scope"]
    and all(.[]; .file == "crates/frost-buf/src/sibling.rs")'

  run --separate-stderr run_ast_grep_scan "$sg_fixture" "$frost_ast_grep" \
    crates
  [ "$status" -ne 0 ]
  printf '%s\n' "$output" | jq -e '
    (map(.ruleId) | sort) == ["rust-allow-unsafe-code-scope", "rust-unsafe-block-scope"]
    and all(.[]; .file == "crates/frost-buf/src/sibling.rs")'
}

@test "ast-grep facade glob rule scopes strictly to crates/frost-collections/src" {
  bats_require_minimum_version 1.5.0
  frost_ast_grep=${AST_GREP:-ast-grep}
  if ! command -v "$frost_ast_grep" >/dev/null 2>&1; then
    skip "optional ast-grep binary is not installed on this host"
  fi
  sg_fixture="$BATS_TEST_TMPDIR/ast grep facade glob"
  mkdir -p "$sg_fixture/verification/ast-grep" \
    "$sg_fixture/crates/frost-collections/src" \
    "$sg_fixture/crates/frost-core/src"
  cp "$BATS_TEST_DIRNAME/../../sgconfig.yml" "$sg_fixture/sgconfig.yml"
  cp -R "$BATS_TEST_DIRNAME/../../verification/ast-grep/rules" \
    "$sg_fixture/verification/ast-grep/rules"
  cat >"$sg_fixture/crates/frost-collections/src/lib.rs" <<'RUST'
use frost_core::read::*;
pub(crate) use frost_core::write::*;
pub use frost_core::Frozen;
pub use frost_core::prelude::*;
pub use frost_core::{Retain, plan::*};
RUST
  cat >"$sg_fixture/crates/frost-core/src/lib.rs" <<'RUST'
pub use crate::read::*;
RUST

  run --separate-stderr run_ast_grep_scan "$sg_fixture" "$frost_ast_grep" \
    crates/frost-core/src/lib.rs
  [ "$status" -eq 0 ]
  printf '%s\n' "$output" | jq -e 'length == 0'

  run --separate-stderr run_ast_grep_scan "$sg_fixture" "$frost_ast_grep" \
    crates
  [ "$status" -ne 0 ]
  printf '%s\n' "$output" | jq -e '
    length == 2
    and all(.[]; .ruleId == "rust-facade-no-glob-reexport" and .file == "crates/frost-collections/src/lib.rs")'
}

@test "zero-alloc runs facade, interval, and trie zero-alloc targets in debug and release modes" {
  run_make zero-alloc
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 18 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--test> <zero_alloc_queries> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--test> <zero_alloc_queries> <--all-features> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--test> <interval_zero_alloc> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--test> <interval_zero_alloc> <--all-features> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'ROSTER <--check-cli> <allocation_accounting> <--cargo-build>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'ROSTER <allocation_accounting> <--cargo-build>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'ROSTER <--check-cli> <exotic_alloc_accounting> <--cargo-build>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'ROSTER <exotic_alloc_accounting> <--cargo-build>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--no-default-features> <--features> <std,interval> <--test> <allocation_accounting> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--no-default-features> <--features> <std,interval> <--test> <allocation_accounting> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--no-default-features> <--features> <std,mphf,filter,succinct,int-set> <--test> <exotic_alloc_accounting> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-collections> <--no-default-features> <--features> <std,mphf,filter,succinct,int-set> <--test> <exotic_alloc_accounting> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-interval> <--test> <int_bridge> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-interval> <--test> <int_bridge> <--all-features> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-trie> <--test> <zero_alloc> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-trie> <--test> <zero_alloc> <--all-features> <--release> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-interval> <--test> <lpm_zero_alloc> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <-p> <frost-interval> <--test> <lpm_zero_alloc> <--all-features> <--release> <--locked>'* ]]
}

@test "fuzz-check runs all five fuzz manifests and fuzz-smoke honors FUZZ_DIR and FUZZ_TARGET" {
  local kache_stub="$BATS_TEST_TMPDIR/kache stub"
  printf '#!/usr/bin/env bash\nprintf "kache 2.3.1\\n"\n' >"$kache_stub"
  chmod +x "$kache_stub"

  run_make fuzz-check
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 5 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <crates/frost-integer/fuzz/Cargo.toml> <--target-dir> <target/fuzz> <--lib> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <crates/frost-interval/fuzz/Cargo.toml> <--target-dir> <target/fuzz> <--lib> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <crates/frost-trie/fuzz/Cargo.toml> <--target-dir> <target/fuzz> <--lib> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <crates/frost-mphf/fuzz/Cargo.toml> <--target-dir> <target/fuzz> <--lib> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <test> <--manifest-path> <crates/frost-filter/fuzz/Cargo.toml> <--target-dir> <target/fuzz> <--lib> <--locked>'* ]]

  : >"$FROST_TEST_LOG"
  run_make fuzz-smoke
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <fuzz> <--version>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <+nightly-2026-11-08> <fuzz> <run> <--fuzz-dir> <crates/frost-integer/fuzz> <--target-dir> <target/fuzz> <ordered_set_algebra> <target/fuzz-corpus/ordered_set_algebra> <crates/frost-integer/fuzz/corpus/ordered_set_algebra> <--> <-runs=64> <-max_total_time=10>'* ]]

  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make fuzz-smoke "KACHE=$kache_stub" \
    FUZZ_DIR=crates/frost-interval/fuzz FUZZ_TARGET=disjoint_interval_algebra \
    FUZZ_RUNS=16 FUZZ_MAX_TIME=5
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 7 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=1 <+nightly-2026-11-08> <fuzz> <run> <--fuzz-dir> <crates/frost-interval/fuzz> <--target-dir> <target/fuzz> <disjoint_interval_algebra> <target/fuzz-corpus/disjoint_interval_algebra> <crates/frost-interval/fuzz/corpus/disjoint_interval_algebra> <--> <-runs=16> <-max_total_time=5>'* ]]
}

@test "temporal runs isolated release exhaustive jiff, time, and alloc-only EpochNanos checks" {
  run_make temporal
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 3 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'<test> <-p> <frost-domain> <--locked> <--no-default-features> <--features> <jiff-0_2> <--release> <--test> <temporal_jiff> <--> <--include-ignored>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<test> <-p> <frost-domain> <--locked> <--no-default-features> <--features> <time-0_3> <--release> <--test> <temporal_time> <--> <--include-ignored>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<test> <-p> <frost-domain> <--locked> <--no-default-features> <--features> <alloc> <--release> <--test> <domains_and_intervals> <core_duration_and_epoch_nanos_affine_duration_max_boundary>'* ]]
}

@test "doctest-codes runs compile-fail-check plus workspace and downstream nightly doctests" {
  cat >"$frost_fixture/scripts/check-compile-fail.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'CALL <check-compile-fail>\n' >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_fixture/scripts/check-compile-fail.sh"
  run_make doctest-codes
  [ "$status" -eq 0 ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 11 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <check-compile-fail>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--workspace> <--doc> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/domain-downstream/Cargo.toml> <--no-default-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/domain-downstream/Cargo.toml> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/int-key-downstream/Cargo.toml> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/int-key-downstream/Cargo.toml> <--features> <roaring-0_12> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/profile-downstream/Cargo.toml> <--no-default-features> <--features> <alloc> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/profile-downstream/Cargo.toml> <--no-default-features> <--features> <arc-swap-1> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/profile-downstream/Cargo.toml> <--all-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/exotic-downstream/Cargo.toml> <--no-default-features> <--locked>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<+nightly-2026-11-08> <test> <--doc> <--manifest-path> <crates/frost-collections/verification/exotic-downstream/Cargo.toml> <--all-features> <--locked>'* ]]
}

@test "FROST_KACHE auto-detects kache, degrades when absent, and honors overrides and opt-out" {
  local kache_stub="$BATS_TEST_TMPDIR/kache stub"
  printf '#!/usr/bin/env bash\nprintf "kache 2.3.1\\n"\n' >"$kache_stub"
  chmod +x "$kache_stub"

  # Auto-enabled when KACHE resolves.
  FROST_TEST_LOG_KACHE=1 run_make build "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *"WRAPPER=$kache_stub KACHE_DISABLED=<unset>"* ]]

  # Degrades cleanly when KACHE is absent (CR-DEP-3).
  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make build "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<unset> KACHE_DISABLED=<unset>'* ]]

  # Respects caller RUSTC_WRAPPER (both custom and explicit empty).
  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 RUSTC_WRAPPER=/custom/wrapper run_make build "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=/custom/wrapper KACHE_DISABLED=<unset>'* ]]

  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 RUSTC_WRAPPER='' run_make build "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=<unset>'* ]]

  # Respects KACHE_DISABLED=1 in auto mode.
  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 KACHE_DISABLED=1 run_make build "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<unset> KACHE_DISABLED=1'* ]]

  # FROST_KACHE=0 explicitly disables caching even when RUSTC_WRAPPER is passed on the Make CLI.
  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make build FROST_KACHE=0 "KACHE=$kache_stub" RUSTC_WRAPPER=/custom/wrapper
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=1'* ]]

  # FROST_KACHE=1 requires kache (fails loudly if missing; overrides CLI RUSTC_WRAPPER/KACHE_DISABLED).
  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make build FROST_KACHE=1 "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -ne 0 ]
  [[ "$output" == *'brew install artagon/aitools/kache'* ]]

  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make build FROST_KACHE=1 "KACHE=$kache_stub" RUSTC_WRAPPER=/custom/wrapper KACHE_DISABLED=1
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *"WRAPPER=$kache_stub KACHE_DISABLED=<unset>"* ]]

  # Invalid FROST_KACHE fails loudly.
  FROST_TEST_LOG_KACHE=1 run_make build FROST_KACHE=maybe
  [ "$status" -ne 0 ]
  [[ "$output" == *'FROST_KACHE must be auto, 1/on/true, or 0/off/false'* ]]
}

@test "specialized verification and coverage lanes bypass kache even when auto-enabled" {
  local kache_stub="$BATS_TEST_TMPDIR/kache stub"
  local frost_rustc="$BATS_TEST_TMPDIR/rustc stub"
  printf '#!/usr/bin/env bash\nprintf "kache 2.3.1\\n"\n' >"$kache_stub"
  printf '#!/usr/bin/env bash\nprintf "rustc 1.99.1\\nrelease: 1.99.1\\nhost: aarch64-apple-darwin\\n"\n' >"$frost_rustc"
  chmod +x "$kache_stub" "$frost_rustc"
  mkdir -p "$frost_fixture/crates/frost-domain/verification/kani" \
    "$frost_fixture/crates/frost-buf/verification/kani" \
    "$frost_fixture/crates/frost-stored/verification/kani" \
    "$frost_fixture/crates/frost-adapters/verification/kani" \
    "$frost_fixture/crates/frost-integer/verification/kani" \
    "$frost_fixture/crates/frost-interval/verification/kani" \
    "$frost_fixture/crates/frost-trie/verification/kani" \
    "$frost_fixture/crates/frost-mphf/verification/kani" \
    "$frost_fixture/crates/frost-filter/verification/kani"

  FROST_TEST_LOG_KACHE=1 run_make miri-survey-0-32-0 "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=1 <+nightly-2026-11-08> <miri> <test>'* ]]

  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 run_make kani "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=1 <kani> <--lib>'* ]]

  : >"$FROST_TEST_LOG"
  FROST_TEST_LOG_KACHE=1 RUSTC="$frost_rustc" run_make coverage "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'WRAPPER=<empty> KACHE_DISABLED=1 <llvm-cov> <--workspace>'* ]]
}

@test "kani selects one literal crate and bypasses kache for its harness" {
  local crate
  for crate in frost-domain frost-buf frost-stored frost-adapters frost-integer frost-interval frost-trie frost-mphf frost-filter; do
    mkdir -p "$frost_fixture/crates/$crate/verification/kani"
    : >"$FROST_TEST_LOG"
    FROST_TEST_LOG_KACHE=1 RUSTC_WRAPPER=/custom/wrapper run_make kani "KANI_CRATE=$crate"
    [ "$status" -eq 0 ]
    [ "$(<"$FROST_TEST_LOG")" = "CALL WRAPPER=/custom/wrapper KACHE_DISABLED=<unset> <kani> <--version>"$'\n'"CALL CRATE=$crate WRAPPER=<empty> KACHE_DISABLED=1 <kani> <--lib>" ]
  done
}

@test "kani rejects unknown or nonliteral selectors before invoking Cargo" {
  local selector
  for selector in no-such-crate frost-core FROST-DOMAIN frost-% 'frost-*' 'frost-domain frost-buf' 'frost-domain ' \
    'frost-domain; false' "\$(error selector is data)" $'frost-domain\nfrost-buf'; do
    run_make kani "KANI_CRATE=$selector"
    [ "$status" -eq 2 ]
    [[ "$output" == *'Unknown KANI_CRATE'* ]]
    [ ! -e "$FROST_TEST_LOG" ]
  done
  KANI_CRATE=" " run_make kani
  [ "$status" -eq 2 ]
  [[ "$output" == *'Unknown KANI_CRATE'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
  KANI_CRATE="\$(error selector is data)" run_make kani
  [ "$status" -eq 2 ]
  [[ "$output" == *'Unknown KANI_CRATE'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "kani with an omitted or empty selector runs all crates in order" {
  local crate expected='CALL <kani> <--version>'
  for crate in frost-domain frost-buf frost-stored frost-adapters frost-integer frost-interval frost-trie frost-mphf frost-filter; do
    mkdir -p "$frost_fixture/crates/$crate/verification/kani"
    expected+=$'\n'"CALL CRATE=$crate <kani> <--lib>"
  done

  run_make kani
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = "$expected" ]

  : >"$FROST_TEST_LOG"
  run_make kani KANI_CRATE=
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = "$expected" ]
}

@test "tools-check reports optional kache availability when present or absent" {
  local frost_sg="$BATS_TEST_TMPDIR/ast-grep stub"
  local kache_stub="$BATS_TEST_TMPDIR/kache stub"
  printf '#!/usr/bin/env bash\nexit 0\n' >"$frost_sg"
  printf '#!/usr/bin/env bash\nprintf "kache 2.3.1\\n"\n' >"$kache_stub"
  chmod +x "$frost_sg" "$kache_stub"

  run_make tools-check "AST_GREP=$frost_sg" \
    "CK=$BATS_TEST_TMPDIR/missing-ck" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" \
    "KACHE=$kache_stub"
  [ "$status" -eq 0 ]
  [[ "$output" == *'kache: kache 2.3.1 (FROST_KACHE=auto; shared host store)'* ]]

  run_make tools-check "AST_GREP=$frost_sg" \
    "CK=$BATS_TEST_TMPDIR/missing-ck" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" \
    "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'kache: UNAVAILABLE (optional; install with: brew install artagon/aitools/kache)'* ]]
}

@test "doc-check, receipt, receipt-check, check, and help expose guardrail targets cleanly" {
  run_make help
  [ "$status" -eq 0 ]
  [[ "$output" == *'make doc-links'* ]]
  [[ "$output" == *'make doc-check'* ]]
  [[ "$output" == *'make receipt '* ]]
  [[ "$output" == *'make receipt-check'* ]]
  [[ "$output" == *'report ck/qmd/kache status'* ]]

  # Verify check target depends on doc-check (H1).
  run_make -n check
  [ "$status" -eq 0 ]
  [[ "$output" == *'scripts/check-doc-links.sh'* ]]
  [[ "$output" == *'scripts/check-doc-meta.sh'* ]]

  cat >"$frost_fixture/scripts/check-doc-meta.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'DOC_META JQ=%s\n' "${JQ:-}" >>"$FROST_TEST_LOG"
STUB
  cat >"$frost_fixture/scripts/phase-receipt.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'RECEIPT ARGS=<%s> JQ=%s GIT=%s PHASE=%s ROUND=%s CHANGE=%s\n' \
  "$*" "${JQ:-}" "${GIT:-}" "${PHASE:-}" "${ROUND:-}" "${CHANGE:-}" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_fixture/scripts/check-doc-meta.sh" "$frost_fixture/scripts/phase-receipt.sh"

  run_make doc-check JQ=/custom/jq
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'DOC_META JQ=/custom/jq'* ]]

  : >"$FROST_TEST_LOG"
  run_make receipt PHASE=E2 ROUND=R1 CHANGE=demo-change JQ=/custom/jq GIT=/custom/git
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'RECEIPT ARGS=<write> JQ=/custom/jq GIT=/custom/git PHASE=E2 ROUND=R1 CHANGE=demo-change'* ]]

  : >"$FROST_TEST_LOG"
  run_make receipt-check JQ=/custom/jq GIT=/custom/git FROST_RECEIPT_BASE_REF=
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'RECEIPT ARGS=<check> JQ=/custom/jq GIT=/custom/git'* ]]

  : >"$FROST_TEST_LOG"
  run_make receipt-check JQ=/custom/jq GIT=/custom/git FROST_RECEIPT_BASE_REF=deadbee
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'RECEIPT ARGS=<check --base-ref deadbee> JQ=/custom/jq GIT=/custom/git'* ]]

  local bats_stub="$BATS_TEST_TMPDIR/bats stub"
  cat >"$bats_stub" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'BATS_STUB FROST_TEST_BATS=<%s> ARGS=<%s>\n' "${FROST_TEST_BATS:-}" "$*" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$bats_stub"

  : >"$FROST_TEST_LOG"
  run_make shell-test "BATS=$bats_stub"
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *"BATS_STUB FROST_TEST_BATS=<$bats_stub> ARGS=<verification/shell>"* ]]
}

@test "tools-check strictly parses ck --status-json top-level index_exists boolean without substring fallback" {
  local frost_sg="$BATS_TEST_TMPDIR/ast-grep stub"
  local ck_stub="$BATS_TEST_TMPDIR/ck stub"
  printf '#!/usr/bin/env bash\nexit 0\n' >"$frost_sg"
  cat >"$ck_stub" <<'STUB'
#!/usr/bin/env bash
if [[ ${1:-} == --version ]]; then
  printf 'ck 0.8.1\n'
elif [[ ${1:-} == --status-json ]]; then
  printf '%s\n' "$FROST_TEST_CK_JSON"
fi
STUB
  chmod +x "$frost_sg" "$ck_stub"

  # Nested object decoy with top-level false must not register as present (M14).
  FROST_TEST_CK_JSON='{"index_exists":false,"nested":{"index_exists":true}}' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (no local index; run: make semantic-index)'* ]]

  # When jq is absent, nested object decoy must report unknown (never substring-match present).
  FROST_TEST_CK_JSON='{"index_exists":false,"nested":{"index_exists":true}}' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "JQ=$BATS_TEST_TMPDIR/missing-jq" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (index status unknown; install jq to inspect --status-json)'* ]]
  [[ "$output" != *'index present'* ]]

  # Malformed JSON or non-boolean index_exists or multi-object stream must report unknown.
  FROST_TEST_CK_JSON='not-valid-json' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (index status unknown; invalid --status-json output)'* ]]

  FROST_TEST_CK_JSON='{"index_exists":"true"}' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (index status unknown; invalid --status-json output)'* ]]

  FROST_TEST_CK_JSON='{"index_exists":false}{"index_exists":true}' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (index status unknown; invalid --status-json output)'* ]]

  # Valid top-level boolean true reports index present.
  FROST_TEST_CK_JSON='{"index_exists":true}' \
    run_make tools-check "AST_GREP=$frost_sg" "CK=$ck_stub" \
    "QMD=$BATS_TEST_TMPDIR/missing-qmd" "KACHE=$BATS_TEST_TMPDIR/missing-kache"
  [ "$status" -eq 0 ]
  [[ "$output" == *'ck: ck 0.8.1 (index present)'* ]]
}

@test "feature isolation metadata guard rejects forbidden test, fuzz, model, proof, and catalog deps" {
  local dep
  for dep in proptest quickcheck libfuzzer-sys loom kani bolero frost-catalog frost-test-support stats_alloc; do
    : >"$FROST_TEST_LOG"
    FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
      "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
      "features":{"default":[]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[{"name":"'"$dep"'","kind":null,"optional":true}]}]}' \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *"frost-collections has forbidden normal dependency $dep"* ]]
    [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
  done

  for dep in loom libfuzzer-sys kani frost-catalog; do
    : >"$FROST_TEST_LOG"
    FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
      "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
      "features":{"default":[]},
      "targets":[{"name":"frost","kind":["lib"]}],
      "dependencies":[{"name":"'"$dep"'","kind":"dev","optional":false}]}]}' \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *"frost-collections has forbidden dev dependency $dep (CR-DEP-3)"* ]]
    [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
  done

  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[{"name":"bolero","kind":"build","optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden build dependency bolero (CR-DEP-3)'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "feature isolation rejects frost-profile-downstream in metadata and tree while clean isolation passes" {
  # Positive control: clean workspace metadata and tree without frost-profile-downstream pass.
  run_make feature-isolation
  [ "$status" -eq 0 ]

  # Negative: normal dependency on frost-profile-downstream fails metadata guard.
  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[{"name":"frost-profile-downstream","kind":null,"optional":true}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden normal dependency frost-profile-downstream'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  # Negative: dev dependency on frost-profile-downstream fails CR-DEP-3 metadata guard.
  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[{"name":"frost-profile-downstream","kind":"dev","optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden dev dependency frost-profile-downstream (CR-DEP-3)'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  # Negative: resolved tree leak of frost-profile-downstream fails roster guard.
  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1frost-profile-downstream v0.0.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-profile-downstream'* ]]

  # Negative: E5 isolated packages (exotic-downstream, trie-fuzz, mphf-kani) fail metadata and tree guards.
  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[{"name":"frost-exotic-downstream","kind":"dev","optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden dev dependency frost-exotic-downstream (CR-DEP-3)'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1frost-mphf-kani v0.0.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-mphf-kani'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1frost-filter-kani v0.0.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-filter-kani'* ]]

  FROST_TEST_TREE_INJECT_PROFILE=all \
    FROST_TEST_TREE_INJECT='1frost-filter-fuzz v0.0.0 []' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'resolves forbidden package frost-filter-fuzz'* ]]
}

@test "feature isolation metadata guard rejects ungated arbitrary and frost-test-support workspace deps" {
  FROST_TEST_METADATA='{"packages":[{"name":"frost-core","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/frost-core/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost_core","kind":["lib"]}],
    "dependencies":[{"name":"arbitrary","kind":null,"optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-core has ungated normal third-party dependency arbitrary (CR-DEP-1)'* ]]

  FROST_TEST_METADATA='{"packages":[{"name":"frost-core","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/frost-core/Cargo.toml",
    "features":{"default":["helper"],"helper":["dep:arbitrary"],"arbitrary-1":["dep:arbitrary"]},
    "targets":[{"name":"frost_core","kind":["lib"]}],
    "dependencies":[{"name":"arbitrary","kind":null,"optional":true}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-core baseline feature default activates arbitrary without arbitrary-1'* ]]

  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-core","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-core/Cargo.toml",
     "features":{},"targets":[{"name":"frost_core","kind":["lib"]}],"dependencies":[]},
    {"name":"frost-test-support","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-test-support/Cargo.toml",
     "features":{},"targets":[{"name":"frost_test_support","kind":["lib"]}],
     "dependencies":[{"name":"frost-core","kind":null,"optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-test-support must not depend on workspace package frost-core (CR-BOUND-1)'* ]]
}

@test "feature isolation tree guard rejects verification tooling and ungated arbitrary across profiles" {
  local crate_name
  for crate_name in loom libfuzzer-sys kani bolero quickcheck frost-catalog; do
    FROST_TEST_TREE_INJECT_PROFILE=all \
      FROST_TEST_TREE_INJECT="1${crate_name} v0.1.0 []" \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *"resolves forbidden package $crate_name"* ]]
  done

  local profile_name
  for profile_name in default alloc int-set interval imbl-7 concurrent-all; do
    FROST_TEST_TREE_INJECT_PROFILE="$profile_name" \
      FROST_TEST_TREE_INJECT='1arbitrary v1.4.2 []' \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *'resolves forbidden package arbitrary'* ]]
  done
}

setup_stub_isolated_harness_fixture() {
  mkdir -p "$frost_fixture/verification/metadata" \
    "$frost_fixture/verification/demo-harness"
  cat >"$frost_fixture/verification/metadata/catalog.json" <<'JSON'
{
  "schema": "frost-verification-catalog/1",
  "isolated": [
    "verification/demo-harness/Cargo.toml"
  ]
}
JSON
  touch "$frost_fixture/verification/demo-harness/Cargo.toml"
  printf '# lockfile\nversion = 4\n' >"$frost_fixture/verification/demo-harness/Cargo.lock"
  export FROST_TEST_METADATA='{"workspace_root":"'"$frost_fixture"'","packages":[{
    "name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[]
  }]}'
  export FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/demo-harness","packages":[
    {"name":"frost-demo-harness","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/demo-harness/Cargo.toml"},
    {"name":"frost-collections","version":"0.4.0","source":null,
     "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml"}
  ]}'
}

@test "isolated-harnesses validates catalog harnesses, lockfiles, workspace isolation, and production linkage" {
  setup_stub_isolated_harness_fixture
  use_crlf_jq
  run_make isolated-harnesses "JQ=$frost_jq"
  [ "$status" -eq 0 ]
  [[ "$output" == *'verified isolated harness: frost-demo-harness'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<check> <--locked> <--manifest-path> <'"$frost_fixture"'/verification/demo-harness/Cargo.toml> <--target-dir> <target/isolated-check> <--all-targets>'* ]]

  # Empty catalog list fails closed.
  printf '{"schema":"frost-verification-catalog/1","isolated":[]}\n' \
    >"$frost_fixture/verification/metadata/catalog.json"
  run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'no isolated verification harnesses discovered'* ]]

  # Missing manifest fails closed.
  setup_stub_isolated_harness_fixture
  rm -f "$frost_fixture/verification/demo-harness/Cargo.toml"
  run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'isolated harness manifest missing'* ]]

  # Missing or empty lockfile fails closed.
  setup_stub_isolated_harness_fixture
  : >"$frost_fixture/verification/demo-harness/Cargo.lock"
  run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'isolated harness lockfile missing or empty'* ]]

  # Shared root workspace (missing [workspace]) fails closed.
  setup_stub_isolated_harness_fixture
  FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'","packages":[
    {"name":"frost-demo-harness","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/demo-harness/Cargo.toml"}
  ]}' run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'shares root workspace'* ]]

  # External registry source for a workspace package fails closed.
  setup_stub_isolated_harness_fixture
  FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/demo-harness","packages":[
    {"name":"frost-demo-harness","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/demo-harness/Cargo.toml"},
    {"name":"frost-collections","version":"0.4.0","source":"registry+https://github.com/rust-lang/crates.io-index",
     "manifest_path":"/registry/frost-collections/Cargo.toml"}
  ]}' run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'from external source'* ]]

  # Shadow path copy for a workspace package fails closed.
  setup_stub_isolated_harness_fixture
  FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/demo-harness","packages":[
    {"name":"frost-demo-harness","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/demo-harness/Cargo.toml"},
    {"name":"frost-collections","version":"0.4.0","source":null,
     "manifest_path":"/shadow/frost-collections/Cargo.toml"}
  ]}' run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'instead of production manifest'* ]]

  # Root workspace package referencing an isolated harness fails closed.
  setup_stub_isolated_harness_fixture
  FROST_TEST_METADATA='{"workspace_root":"'"$frost_fixture"'","packages":[{
    "name":"frost-collections","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost","kind":["lib"]}],
    "dependencies":[{"name":"frost-demo-harness","kind":"dev","optional":false}]
  }]}' run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'is depended on by a root workspace package'* ]]
}

@test "dep-isolation and check wire all dependency guards without running Cargo on dry run" {
  run_make help
  [ "$status" -eq 0 ]
  [[ "$output" == *'make dep-isolation'* ]]
  [[ "$output" == *'make feature-isolation'* ]]
  [[ "$output" == *'make feature-forwarding'* ]]
  [[ "$output" == *'make isolated-harnesses'* ]]

  run_make -n dep-isolation feature-isolation isolated-harnesses
  [ "$status" -eq 0 ]
  [ ! -e "$FROST_TEST_LOG" ]

  run_make -n check
  [ "$status" -eq 0 ]
  [[ "$output" == *'forbidden_isolated'* ]]
  [[ "$output" == *'CR-FEAT-4 feature forwarding verified'* ]]
  [[ "$output" == *'verified isolated harness:'* ]]
}

@test "non-mutating real-Cargo positive and negative fixtures verify isolation end to end" {
  local real_cargo
  real_cargo=$(command -v cargo)
  local real_cargo_home="$BATS_TEST_TMPDIR/cargo-home"
  mkdir -p "$real_cargo_home"
  local real_ws="$BATS_TEST_TMPDIR/real workspace"
  mkdir -p "$real_ws/crates/frost-core/src" \
    "$real_ws/crates/frost-collections/src" \
    "$real_ws/verification/metadata" \
    "$real_ws/verification/demo-harness/src"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$real_ws/Makefile"

  cat >"$real_ws/Cargo.toml" <<'TOML'
[workspace]
members = ["crates/*"]
resolver = "3"
TOML
  cat >"$real_ws/crates/frost-core/Cargo.toml" <<'TOML'
[package]
name = "frost-core"
version = "0.4.0"
edition = "2024"
publish = false
TOML
  printf 'pub fn answer() -> u32 { 42 }\n' >"$real_ws/crates/frost-core/src/lib.rs"

  cat >"$real_ws/crates/frost-collections/Cargo.toml" <<'TOML'
[package]
name = "frost-collections"
version = "0.4.0"
edition = "2024"
publish = false

[dependencies]
frost-core = { path = "../frost-core" }
TOML
  printf 'pub fn facade_answer() -> u32 { frost_core::answer() }\n' \
    >"$real_ws/crates/frost-collections/src/lib.rs"

  cat >"$real_ws/verification/metadata/catalog.json" <<'JSON'
{
  "schema": "frost-verification-catalog/1",
  "isolated": [
    "verification/demo-harness/Cargo.toml"
  ]
}
JSON

  cat >"$real_ws/verification/demo-harness/Cargo.toml" <<'TOML'
[package]
name = "demo-harness"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
frost-collections = { path = "../../crates/frost-collections" }
TOML
  printf 'pub fn check() -> u32 { frost_collections::facade_answer() }\n' \
    >"$real_ws/verification/demo-harness/src/lib.rs"

  CARGO_HOME="$real_cargo_home" "$real_cargo" generate-lockfile --offline --manifest-path "$real_ws/Cargo.toml"
  CARGO_HOME="$real_cargo_home" "$real_cargo" generate-lockfile --offline --manifest-path "$real_ws/verification/demo-harness/Cargo.toml"

  # Positive fixture: isolated harness has its own [workspace], lockfile, and local linkage.
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$real_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 isolated-harnesses
  [ "$status" -eq 0 ]
  [[ "$output" == *'verified isolated harness: demo-harness'* ]]

  # Negative fixture 1: missing isolated Cargo.lock is rejected.
  mv "$real_ws/verification/demo-harness/Cargo.lock" "$real_ws/verification/demo-harness/Cargo.lock.bak"
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$real_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'isolated harness lockfile missing or empty'* ]]
  mv "$real_ws/verification/demo-harness/Cargo.lock.bak" "$real_ws/verification/demo-harness/Cargo.lock"

  # Negative fixture 2: removing [workspace] from isolated harness is rejected.
  cat >"$real_ws/verification/demo-harness/Cargo.toml" <<'TOML'
[package]
name = "demo-harness"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
frost-collections = { path = "../../crates/frost-collections" }
TOML
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$real_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 isolated-harnesses
  [ "$status" -ne 0 ]

  # Negative fixture 3: pointing isolated harness at a shadow copy outside workspace is rejected.
  local shadow_dir="$BATS_TEST_TMPDIR/shadow-crates"
  mkdir -p "$shadow_dir"
  cp -R "$real_ws/crates/frost-core" "$shadow_dir/frost-core"
  cp -R "$real_ws/crates/frost-collections" "$shadow_dir/frost-collections"
  cat >"$real_ws/verification/demo-harness/Cargo.toml" <<TOML
[package]
name = "demo-harness"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
frost-collections = { path = "$shadow_dir/frost-collections" }
TOML
  rm -f "$real_ws/verification/demo-harness/Cargo.lock"
  CARGO_HOME="$real_cargo_home" "$real_cargo" generate-lockfile --offline --manifest-path "$real_ws/verification/demo-harness/Cargo.toml"
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$real_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'instead of production manifest'* ]]

  # Negative fixture 4: synthetic leaky normal tooling dep and ungated arbitrary in a real Cargo workspace.
  local leak_ws="$BATS_TEST_TMPDIR/real leak"
  local ext_deps="$BATS_TEST_TMPDIR/ext-deps"
  mkdir -p "$leak_ws/crates/frost-collections/src" \
    "$ext_deps/proptest/src" \
    "$ext_deps/arbitrary/src"
  cp "$BATS_TEST_DIRNAME/../../Makefile" "$leak_ws/Makefile"
  cat >"$leak_ws/Cargo.toml" <<'TOML'
[workspace]
members = ["crates/*"]
resolver = "3"
TOML
  cat >"$ext_deps/proptest/Cargo.toml" <<'TOML'
[package]
name = "proptest"
version = "0.1.0"
edition = "2024"
publish = false
TOML
  : >"$ext_deps/proptest/src/lib.rs"
  cat >"$ext_deps/arbitrary/Cargo.toml" <<'TOML'
[package]
name = "arbitrary"
version = "0.1.0"
edition = "2024"
publish = false
TOML
  : >"$ext_deps/arbitrary/src/lib.rs"
  : >"$leak_ws/crates/frost-collections/src/lib.rs"

  cat >"$leak_ws/crates/frost-collections/Cargo.toml" <<TOML
[package]
name = "frost-collections"
version = "0.4.0"
edition = "2024"
publish = false

[dependencies]
proptest = { path = "$ext_deps/proptest" }
TOML
  CARGO_HOME="$real_cargo_home" "$real_cargo" generate-lockfile --offline --manifest-path "$leak_ws/Cargo.toml"
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$leak_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden normal dependency proptest'* ]]

  cat >"$leak_ws/crates/frost-collections/Cargo.toml" <<TOML
[package]
name = "frost-collections"
version = "0.4.0"
edition = "2024"
publish = false

[dependencies]
arbitrary = { path = "$ext_deps/arbitrary" }
TOML
  rm -f "$leak_ws/Cargo.lock"
  CARGO_HOME="$real_cargo_home" "$real_cargo" generate-lockfile --offline --manifest-path "$leak_ws/Cargo.toml"
  CARGO_HOME="$real_cargo_home" run "$frost_make" --no-print-directory -C "$leak_ws" \
    "SHELL=$frost_bash" "CARGO=$real_cargo" FROST_KACHE=0 feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has ungated normal third-party dependency arbitrary (CR-DEP-1)'* ]]
}

@test "miri skips the 100k dense chunk-edge test in the 32-bit integer_sets selector" {
  cat >"$frost_fixture/scripts/check-compile-fail.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'CALL <check-compile-fail>\n' >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_fixture/scripts/check-compile-fail.sh"
  run_make miri MIRI_SURVEY_JOBS=1 MIRI_SURVEY_SHARDS=miri-survey-0-32-0
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <+nightly-2026-11-08> <miri> <test> <-p> <frost-integer> <--locked> <--no-default-features> <--features> <int-set> <--target> <i686-unknown-linux-gnu> <--test> <integer_sets> <dense_> <--> <--test-threads=1> <--skip> <mixed_counts_clip_dense_words_at_chunk_edges>'* ]]
}

@test "mutants creates its output directory before invoking cargo mutants" {
  local mutants_cargo="$BATS_TEST_TMPDIR/cargo mutants stub"
  cat >"$mutants_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'CALL' >>"$FROST_TEST_LOG"
printf ' <%s>' "$@" >>"$FROST_TEST_LOG"
printf '\n' >>"$FROST_TEST_LOG"
if [[ $1 == "${FROST_TEST_FAIL_COMMAND:-}" ]]; then
  exit 31
fi
if [[ $1 == mutants && ${2:-} != --version ]]; then
  prev=
  out_dir=
  for argument in "$@"; do
    if [[ $prev == --output ]]; then
      out_dir=$argument
      break
    fi
    prev=$argument
  done
  if [[ -z $out_dir || ! -d $out_dir ]]; then
    printf 'error: output directory missing before cargo mutants: %s\n' "$out_dir" >&2
    exit 42
  fi
fi
STUB
  chmod +x "$mutants_cargo"

  FROST_TEST_FAIL_COMMAND=mutants run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$mutants_cargo" mutants
  [ "$status" -ne 0 ]
  [ ! -e "$frost_fixture/target/mutants" ]

  : >"$FROST_TEST_LOG"
  [ ! -e "$frost_fixture/target" ]
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$mutants_cargo" mutants
  [ "$status" -eq 0 ]
  [ -d "$frost_fixture/target/mutants" ]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 2 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <mutants> <--version>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <mutants> <--config> <.config/mutants.toml> <--output> <target/mutants>'* ]]

  : >"$FROST_TEST_LOG"
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$mutants_cargo" \
    "MUTANTS_OUTPUT_DIR=nested area/mutants" mutants
  [ "$status" -eq 0 ]
  [ -d "$frost_fixture/nested area/mutants" ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <mutants> <--config> <.config/mutants.toml> <--output> <nested area/mutants>'* ]]
}

setup_bench_scripts_fixture() {
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-native.sh" "$frost_fixture/scripts/bench-native.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-criterion.sh" "$frost_fixture/scripts/bench-criterion.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh" "$frost_fixture/scripts/bench-lock.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-selector.sh" "$frost_fixture/scripts/bench-selector.sh"
  chmod +x "$frost_fixture/scripts/bench-native.sh" "$frost_fixture/scripts/bench-criterion.sh" "$frost_fixture/scripts/bench-lock.sh" "$frost_fixture/scripts/bench-selector.sh"
}

@test "W1-A bench, coverage, mutation, and deny targets appear in help and dry runs invoke no Cargo" {
  run_make help
  [ "$status" -eq 0 ]
  [[ "$output" == *'make bench '* ]]
  [[ "$output" == *'make bench-list '* ]]
  [[ "$output" == *'make bench-quick '* ]]
  [[ "$output" == *'make bench-criterion '* ]]
  [[ "$output" == *'make coverage-profiles '* ]]
  [[ "$output" == *'make mutants-priority '* ]]
  [[ "$output" == *'make deny '* ]]
  [[ "$output" == *'make deny-advisories '* ]]

  run_make -n bench bench-list bench-quick bench-criterion coverage-branch coverage-profiles mutants-priority deny deny-advisories
  [ "$status" -eq 0 ]
  [[ "$output" == *'scripts/bench-native.sh run'* ]]
  [[ "$output" == *'scripts/bench-native.sh list'* ]]
  [[ "$output" == *'scripts/bench-native.sh quick'* ]]
  [[ "$output" == *'scripts/bench-criterion.sh'* ]]
  [[ "$output" == *'scripts/coverage-observe.sh branch'* ]]
  [[ "$output" == *'scripts/coverage-observe.sh profiles'* ]]
  [[ "$output" == *'scripts/mutation-baseline.sh run-shard'* ]]
  [[ "$output" == *'deny --offline check licenses bans sources'* ]]
  [[ "$output" == *'deny check advisories'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "bench, callgrind, pilot, coverage, and mutation selectors block Make expansion, metacharacters, leading dashes, and newlines" {
  setup_bench_scripts_fixture
  cp "$BATS_TEST_DIRNAME/../../scripts/coverage-observe.sh" "$frost_fixture/scripts/coverage-observe.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/mutation-baseline.sh" "$frost_fixture/scripts/mutation-baseline.sh"
  mkdir -p "$frost_fixture/verification/coverage" "$frost_fixture/verification/mutation"
  cp "$BATS_TEST_DIRNAME/../coverage/coverage-policy.json" "$frost_fixture/verification/coverage/"
  cp "$BATS_TEST_DIRNAME/../mutation/priority-shards.json" "$frost_fixture/verification/mutation/"
  chmod +x "$frost_fixture/scripts/coverage-observe.sh" "$frost_fixture/scripts/mutation-baseline.sh"

  local kache_stub="$BATS_TEST_TMPDIR/kache stub"
  printf '#!/usr/bin/env bash\nexit 0\n' >"$kache_stub"
  chmod +x "$kache_stub"

  local nl_sel=$'ordered_sets\nnext'
  local err_sel="\$(error unexpected_expansion)"
  local bad_val
  for bad_val in "$err_sel" 'foo;touch pwn' '--help' "$nl_sel"; do
    run_make bench FROST_KACHE=on "KACHE=$kache_stub" "BENCH=$bad_val"
    [ "$status" -eq 2 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [[ "$output" == *'invalid BENCH'* ]]
    [ ! -e "$FROST_TEST_LOG" ]

    run_make bench FROST_KACHE=on "KACHE=$kache_stub" "BENCH_PKG=$bad_val"
    [ "$status" -eq 2 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [[ "$output" == *'invalid BENCH_PKG'* ]]
    [ ! -e "$FROST_TEST_LOG" ]

    run_make bench-callgrind FROST_KACHE=on "KACHE=$kache_stub" "CALLGRIND_BENCH=$bad_val"
    [ "$status" -eq 2 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [[ "$output" == *'invalid CALLGRIND_BENCH'* ]]
    [ ! -e "$FROST_TEST_LOG" ]

    run_make isolated-harnesses FROST_KACHE=on "KACHE=$kache_stub" "CHECK_CRITERION_PILOT=$bad_val"
    [ "$status" -eq 2 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [[ "$output" == *'CHECK_CRITERION_PILOT must be empty, 0, or 1'* ]]
    [ ! -e "$FROST_TEST_LOG" ]
  done

  # BENCH_FILTER rejects Make expansion, shell space/pipe, leading dash, and newlines.
  for bad_val in "$err_sel" 'a | b' '--bench' "$nl_sel"; do
    run_make bench FROST_KACHE=on "KACHE=$kache_stub" "BENCH_FILTER=$bad_val"
    [ "$status" -eq 2 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [[ "$output" == *'invalid BENCH_FILTER'* ]]
    [ ! -e "$FROST_TEST_LOG" ]
  done

  # Environment-provided $(error ...) selectors are also never expanded during parse-time $(shell ...).
  BENCH="$err_sel" run_make bench FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'invalid BENCH'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  BENCH="$err_sel" run_make bench-callgrind FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'invalid CALLGRIND_BENCH'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  COVERAGE_PROFILE="$err_sel" run_make coverage-profiles FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'unknown coverage profile'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  MUTATION_SHARD="$err_sel" run_make mutants-priority FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'unknown mutation shard'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # CLI and environment benchmark/criterion/deny selectors must never expand during Make parse-time $(shell ...).
  local bench_flag
  for bench_flag in FROST_BENCH_LIST FROST_BENCH_FILTER FROST_BENCH_QUICK \
    BENCH_TAGS FROST_BENCH_TAGS BENCH_SCALING FROST_BENCH_SCALING \
    BENCH_VIZ_INPUT BENCH_VIZ_CANDIDATE BENCH_VIZ_ALLOC BENCH_VIZ_RESULTS \
    BENCH_VIZ_SVG_DIR BENCH_VIZ_HTML_DIR CRITERION_ROUNDS CRITERION_COLD_ROUNDS; do
    run_make -n bench FROST_KACHE=on "KACHE=$kache_stub" "$bench_flag=$err_sel"
    [ "$status" -eq 0 ]
    [[ "$output" != *'*** unexpected_expansion'* ]]
    [ ! -e "$FROST_TEST_LOG" ]

    env "$bench_flag=$err_sel" "$frost_make" --no-print-directory -C "$frost_fixture" \
      "SHELL=$frost_bash" "CARGO=$frost_cargo" -n bench FROST_KACHE=on "KACHE=$kache_stub"
    [ ! -e "$FROST_TEST_LOG" ]
  done

  # CLI and env BENCH_TAGS / raw FROST_BENCH_TAGS reject $(error ...) safely in bench-native.sh with exit 2.
  run_make bench FROST_KACHE=on "KACHE=$kache_stub" "BENCH_TAGS=$err_sel"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'invalid BENCH_TAGS / FROST_BENCH_TAGS'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  BENCH_TAGS="$err_sel" run_make bench FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'invalid BENCH_TAGS / FROST_BENCH_TAGS'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  run_make bench FROST_KACHE=on "KACHE=$kache_stub" "FROST_BENCH_TAGS=$err_sel"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'raw FROST_BENCH_TAGS is rejected'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  FROST_BENCH_TAGS="$err_sel" run_make bench FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'raw FROST_BENCH_TAGS is rejected'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  run_make bench-criterion FROST_KACHE=on "KACHE=$kache_stub" "CRITERION_COLD_ROUNDS=$err_sel"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'CRITERION_COLD_ROUNDS must be'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  CRITERION_COLD_ROUNDS="$err_sel" run_make bench-criterion FROST_KACHE=on "KACHE=$kache_stub"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'CRITERION_COLD_ROUNDS must be'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  run_make deny-advisories FROST_KACHE=on "KACHE=$kache_stub" "DENY_OFFLINE=$err_sel"
  [ "$status" -eq 2 ]
  [[ "$output" != *'*** unexpected_expansion'* ]]
  [[ "$output" == *'DENY_OFFLINE must be'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
}

@test "bench runs exact Cargo argv, allows factory semicolon filters, clears ambient FROST_BENCH_LIST, and rejects ambiguity or zero matches" {
  setup_bench_scripts_fixture
  mkdir -p "$frost_fixture/crates/pkg-a/verification/metadata" \
    "$frost_fixture/crates/pkg-b/verification/metadata"
  cat >"$frost_fixture/crates/pkg-a/verification/metadata/bench-inventory.json" <<'JSON'
{
  "schema": "frost-bench-inventory/1",
  "targets": {
    "benches/shared.rs": [
      {"name": "factory.uniform;n=64.lookup", "timing": "operation"}
    ],
    "benches/unique_a.rs": [
      {"name": "alpha.n64.lookup", "timing": "operation"}
    ]
  }
}
JSON
  cat >"$frost_fixture/crates/pkg-b/verification/metadata/bench-inventory.json" <<'JSON'
{
  "schema": "frost-bench-inventory/1",
  "targets": {
    "benches/shared.rs": [
      {"name": "beta.n64.lookup", "timing": "operation"}
    ]
  }
}
JSON

  local bench_cargo="$BATS_TEST_TMPDIR/bench cargo stub"
  export FROST_BENCH_STUB_META='{"workspace_members":["pkg-a-id","pkg-b-id"],"packages":[
    {"id":"pkg-a-id","name":"pkg-a","manifest_path":"'"$frost_fixture"'/crates/pkg-a/Cargo.toml",
     "targets":[
       {"name":"shared","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/pkg-a/benches/shared.rs"},
       {"name":"unique_a","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/pkg-a/benches/unique_a.rs"}
     ]},
    {"id":"pkg-b-id","name":"pkg-b","manifest_path":"'"$frost_fixture"'/crates/pkg-b/Cargo.toml",
     "targets":[
       {"name":"shared","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/pkg-b/benches/shared.rs"}
     ]}
  ]}'
  cat >"$bench_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == -V ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' "$FROST_BENCH_STUB_META"
  exit 0
fi
{
  printf 'CALL LIST=%s FILTER=%s QUICK=%s' \
    "${FROST_BENCH_LIST-<unset>}" "${FROST_BENCH_FILTER-<unset>}" "${FROST_BENCH_QUICK-<unset>}"
  printf ' <%s>' "$@"
  printf '\n'
} >>"$FROST_TEST_LOG"
if [[ ${1:-} == bench ]]; then
  printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
  printf 'factory.uniform;n=64.lookup,10,12.5,11.0,14.0,11.0,12.0,12.5,12.5,13.0,13.5,14.0\n'
fi
STUB
  chmod +x "$bench_cargo"

  # Ambiguous BENCH across pkg-a and pkg-b fails closed with exit 2.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$bench_cargo" bench BENCH=shared
  [ "$status" -eq 2 ]
  [[ "$output" == *'ambiguous BENCH target'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # Unknown BENCH_PKG fails closed with exit 2.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$bench_cargo" bench BENCH_PKG=no_such_pkg
  [ "$status" -eq 2 ]
  [[ "$output" == *'unknown BENCH_PKG'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # Zero-match BENCH_FILTER fails closed with exit 2 before running Cargo bench.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$bench_cargo" bench BENCH_PKG=pkg-a BENCH=shared BENCH_FILTER=no_such_case
  [ "$status" -eq 2 ]
  [[ "$output" == *'matched zero registered cases'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # Valid factory semicolon filter passes exact argv, emits pure CSV starting with header (zero '#' lines), and clears ambient FROST_BENCH_LIST=1.
  FROST_BENCH_LIST=1 run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$bench_cargo" bench \
    BENCH_PKG=pkg-a BENCH=shared 'BENCH_FILTER=factory.uniform;n=64'
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns' ]
  [[ "$output" != *'#'* ]]
  [[ "$output" == *'factory.uniform;n=64.lookup,10,12.5'* ]]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL LIST=<unset> FILTER=factory.uniform;n=64 QUICK=<unset> <bench> <--locked> <--profile> <bench> <--all-features> <-p> <pkg-a> <--bench> <shared>' ]

  # Full run mode rejects a quick-mode in-band marker emitted by a benchmark.
  local quick_marker_cargo="$BATS_TEST_TMPDIR/quick marker cargo stub"
  cat >"$quick_marker_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == -V ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' "$FROST_BENCH_STUB_META"
  exit 0
fi
printf '# frost-bench mode=quick publishable=false\n'
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'factory.uniform;n=64.lookup,10,12.5,11.0,14.0,11.0,12.0,12.5,12.5,13.0,13.5,14.0\n'
STUB
  chmod +x "$quick_marker_cargo"
  CARGO="$quick_marker_cargo" BENCH_PKG=pkg-a BENCH=shared \
    run "$frost_bash" "$frost_fixture/scripts/bench-native.sh" run
  [ "$status" -eq 1 ]
  [[ "$output" == *'emitted quick-mode marker during run run'* ]]

  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$quick_marker_cargo" bench BENCH_PKG=pkg-a BENCH=shared
  [ "$status" -ne 0 ]
  [[ "$output" == *'emitted quick-mode marker during run run'* ]]
}

@test "bench-list validates full inventory parity before display filtering and outputs TSV" {
  bats_require_minimum_version 1.5.0
  setup_bench_scripts_fixture
  mkdir -p "$frost_fixture/crates/pkg-a/verification/metadata"
  local list_cargo="$BATS_TEST_TMPDIR/list cargo stub"
  export FROST_LIST_STUB_META='{"workspace_members":["pkg-a-id"],"packages":[
    {"id":"pkg-a-id","name":"pkg-a","manifest_path":"'"$frost_fixture"'/crates/pkg-a/Cargo.toml",
     "targets":[
       {"name":"ordered_sets","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/pkg-a/benches/ordered_sets.rs"}
     ]}
  ]}'
  cat >"$list_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' "$FROST_LIST_STUB_META"
  exit 0
fi
{
  printf 'CALL LIST=%s FILTER=%s' "${FROST_BENCH_LIST-<unset>}" "${FROST_BENCH_FILTER-<unset>}"
  printf ' <%s>' "$@"
  printf '\n'
} >>"$FROST_TEST_LOG"
if [[ ${1:-} == bench ]]; then
  printf 'case\tordered.n64.hit\toperation\n'
  printf 'case\tordered.n64.miss\toperation\n'
fi
STUB
  chmod +x "$list_cargo"

  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$list_cargo" bench-list BENCH_FILTER=ordered.n64.hit
  [ "$status" -eq 0 ]
  [ "$output" = $'target\tpkg-a\tordered_sets\t1\ncase\tordered.n64.hit\toperation\nsummary\t1\t1' ]
  # Listing invokes bench with FROST_BENCH_LIST=1 and unset FROST_BENCH_FILTER, then catalog inventory.
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL LIST=1 FILTER=<unset> <bench> <--locked> <--profile> <bench> <--all-features> <-p> <pkg-a> <--bench> <ordered_sets>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<run> <--locked> <--manifest-path> <verification/catalog/Cargo.toml>'*'<inventory> <benches/ordered_sets.rs>'* ]]

  # Zero-match display filter exits 2.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$list_cargo" bench-list BENCH_FILTER=no_such_case
  [ "$status" -eq 2 ]
  [[ "$output" == *'matched zero cases'* ]]
}

@test "bench-quick enforces its exact 7-target roster and rejects selectors" {
  setup_bench_scripts_fixture

  # Selector rejection happens before Cargo.
  local sel
  for sel in 'BENCH_PKG=frost-stored' 'BENCH=ordered_sets' 'BENCH_FILTER=n64'; do
    run_make bench-quick "$sel"
    [ "$status" -eq 2 ]
    [[ "$output" == *'bench-quick rejects BENCH_PKG, BENCH, and BENCH_FILTER selectors'* ]]
    [ ! -e "$FROST_TEST_LOG" ]
  done

  mkdir -p "$frost_fixture/crates/frost-stored" \
    "$frost_fixture/crates/frost-collections" \
    "$frost_fixture/crates/frost-concurrent"
  local quick_cargo="$BATS_TEST_TMPDIR/quick cargo stub"
  export FROST_QUICK_STUB_META='{"workspace_members":["s","c","k"],"packages":[
    {"id":"s","name":"frost-stored","manifest_path":"'"$frost_fixture"'/crates/frost-stored/Cargo.toml",
     "targets":[
       {"name":"hashed_collections","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-stored/benches/hashed_collections.rs"},
       {"name":"bags_multimaps_bimaps","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-stored/benches/bags_multimaps_bimaps.rs"},
       {"name":"ordered_sets","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-stored/benches/ordered_sets.rs"},
       {"name":"adaptive_maps","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-stored/benches/adaptive_maps.rs"}
     ]},
    {"id":"c","name":"frost-collections","manifest_path":"'"$frost_fixture"'/crates/frost-collections/Cargo.toml",
     "targets":[
       {"name":"set_operations","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-collections/benches/set_operations.rs"},
       {"name":"performance_review","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-collections/benches/performance_review.rs"}
     ]},
    {"id":"k","name":"frost-concurrent","manifest_path":"'"$frost_fixture"'/crates/frost-concurrent/Cargo.toml",
     "targets":[
       {"name":"snapshots","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/frost-concurrent/benches/snapshots.rs"}
     ]}
  ]}'
  cat >"$quick_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == -V ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' "$FROST_QUICK_STUB_META"
  exit 0
fi
{
  printf 'CALL QUICK=%s' "${FROST_BENCH_QUICK-<unset>}"
  printf ' <%s>' "$@"
  printf '\n'
} >>"$FROST_TEST_LOG"
no_run=0
bench_name=''
prev=''
for arg in "$@"; do
  if [[ $arg == --no-run ]]; then
    no_run=1
  elif [[ $prev == --bench ]]; then
    bench_name=$arg
  fi
  prev=$arg
done
if [[ $no_run -eq 1 && ${FROST_QUICK_FAIL_COMPILE:-0} == 1 ]]; then
  printf 'simulated compile error\n' >&2
  exit 17
fi
if [[ $no_run -eq 0 ]]; then
  printf '# frost-bench mode=quick publishable=false\n'
  printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
  printf '%s.sample,10,5.0,4.0,6.0,4.0,4.5,5.0,5.0,5.5,5.5,6.0\n' "$bench_name"
fi
STUB
  chmod +x "$quick_cargo"

  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$quick_cargo" bench-quick
  [ "$status" -eq 0 ]
  [[ "${lines[0]}" == '# frost-bench mode=quick publishable=false' ]]
  # 7 --no-run compile calls + 7 FROST_BENCH_QUICK=1 run calls = 14 calls.
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 14 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL QUICK=1 <bench> <--locked> <--profile> <bench> <--all-features> <-p> <frost-stored> <--bench> <hashed_collections>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL QUICK=1 <bench> <--locked> <--profile> <bench> <--all-features> <-p> <frost-concurrent> <--bench> <snapshots>'* ]]
  local host_files=("$frost_fixture"/target/bench-runs/quick-*/host.json)
  jq -e '.mode == "quick" and .publishable == false' "${host_files[0]}"

  # W1-H6: Quick-mode compile failure must preserve exact non-zero exit code (17) and skip timing runs.
  : >"$FROST_TEST_LOG"
  FROST_QUICK_FAIL_COMPILE=1 CARGO="$quick_cargo" \
    run "$frost_bash" "$frost_fixture/scripts/bench-native.sh" quick
  [ "$status" -eq 17 ]
  [[ "$output" == *'quick compile failed'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  : >"$FROST_TEST_LOG"
  FROST_QUICK_FAIL_COMPILE=1 run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$quick_cargo" bench-quick
  [ "$status" -ne 0 ]
  [[ "$output" == *'quick compile failed'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
}

@test "bench-criterion rejects selectors and rounds below five before invoking Cargo" {
  setup_bench_scripts_fixture
  local sel
  for sel in 'BENCH_PKG=frost-stored' 'BENCH=ordered_sets' 'BENCH_FILTER=ordered' 'CRITERION_ROUNDS=4'; do
    run_make bench-criterion "$sel"
    [ "$status" -eq 2 ]
    [ ! -e "$FROST_TEST_LOG" ]
  done
}

@test "feature isolation rejects criterion and frost-criterion-pilot leakage and non-empty frost-test-support dependencies" {
  local dep kind
  for dep in criterion frost-criterion-pilot; do
    for kind in dev build; do
      : >"$FROST_TEST_LOG"
      FROST_TEST_METADATA='{"packages":[{"name":"frost-collections","version":"0.4.0",
        "manifest_path":"'"$frost_fixture"'/crates/member dir/Cargo.toml",
        "features":{"default":[]},
        "targets":[{"name":"frost","kind":["lib"]}],
        "dependencies":[{"name":"'"$dep"'","kind":"'"$kind"'","optional":false}]}]}' \
        run_make feature-isolation
      [ "$status" -ne 0 ]
      [[ "$output" == *"frost-collections has forbidden $kind dependency $dep (CR-DEP-3)"* ]]
      [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
    done

    FROST_TEST_TREE_INJECT_PROFILE=all \
      FROST_TEST_TREE_INJECT="1${dep} v0.5.1 []" \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *"resolves forbidden package $dep"* ]]
  done

  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-test-support","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-test-support/Cargo.toml",
     "features":{},"targets":[{"name":"frost_test_support","kind":["lib"]}],
     "dependencies":[{"name":"serde","kind":null,"optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-test-support must have empty [dependencies] (found serde; CR-BOUND-1)'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  # W1-H2: Reject inbound build-dependency on frost-test-support across all workspace packages.
  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-collections","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-collections/Cargo.toml",
     "features":{},"targets":[{"name":"frost","kind":["lib"]}],
     "dependencies":[{"name":"frost-test-support","kind":"build","optional":false}]},
    {"name":"frost-test-support","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-test-support/Cargo.toml",
     "features":{},"targets":[{"name":"frost_test_support","kind":["lib"]}],
     "dependencies":[]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-collections has forbidden build dependency frost-test-support (CR-BOUND-1)'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  # W1-H2: Reject non-lib workspace package inbound build/normal dependency on frost-test-support.
  : >"$FROST_TEST_LOG"
  FROST_TEST_METADATA='{"packages":[
    {"name":"frost-collections","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-collections/Cargo.toml",
     "features":{},"targets":[{"name":"frost","kind":["lib"]}],
     "dependencies":[]},
    {"name":"frost-helper-bin","version":"0.4.0",
     "manifest_path":"'"$frost_fixture"'/crates/frost-helper-bin/Cargo.toml",
     "features":{},"targets":[{"name":"frost-helper","kind":["bin"]}],
     "dependencies":[{"name":"frost-test-support","kind":"build","optional":false}]}]}' \
    run_make feature-isolation
  [ "$status" -ne 0 ]
  [[ "$output" == *'frost-helper-bin has forbidden build dependency frost-test-support (CR-BOUND-1)'* ]]
  [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]

  # W1-H2: Reject ANY outbound dependency on frost-test-support (including dev and build deps).
  for kind in dev build; do
    : >"$FROST_TEST_LOG"
    FROST_TEST_METADATA='{"packages":[
      {"name":"frost-test-support","version":"0.4.0",
       "manifest_path":"'"$frost_fixture"'/crates/frost-test-support/Cargo.toml",
       "features":{},"targets":[{"name":"frost_test_support","kind":["lib"]}],
       "dependencies":[{"name":"proptest","kind":"'"$kind"'","optional":false}]}]}' \
      run_make feature-isolation
    [ "$status" -ne 0 ]
    [[ "$output" == *"frost-test-support must have zero dependencies of any kind (found $kind dependency proptest; CR-BOUND-1)"* ]]
    [ "$(wc -l <"$FROST_TEST_LOG")" -eq 1 ]
  done
}

@test "isolated-harnesses runs criterion-pilot structurally by default and full check when CHECK_CRITERION_PILOT=1" {
  mkdir -p "$frost_fixture/verification/metadata" \
    "$frost_fixture/verification/criterion-pilot"
  cat >"$frost_fixture/verification/metadata/catalog.json" <<'JSON'
{
  "schema": "frost-verification-catalog/1",
  "isolated": [
    "verification/criterion-pilot/Cargo.toml"
  ]
}
JSON
  touch "$frost_fixture/verification/criterion-pilot/Cargo.toml"
  printf '# lockfile\nversion = 4\n' >"$frost_fixture/verification/criterion-pilot/Cargo.lock"
  export FROST_TEST_METADATA='{"workspace_root":"'"$frost_fixture"'","packages":[{
    "name":"frost-stored","version":"0.4.0",
    "manifest_path":"'"$frost_fixture"'/crates/frost-stored/Cargo.toml",
    "features":{"default":[]},
    "targets":[{"name":"frost_stored","kind":["lib"]}],
    "dependencies":[]
  }]}'
  export FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/criterion-pilot","packages":[
    {"name":"frost-criterion-pilot","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/criterion-pilot/Cargo.toml",
     "dependencies":[
       {"name":"criterion","kind":"dev","source":"registry+https://github.com/rust-lang/crates.io-index","path":null},
       {"name":"frost-stored","kind":"dev","source":null,"path":"'"$frost_fixture"'/crates/frost-stored"}
     ]}
  ]}'

  # Default skips cargo check and uses --no-deps metadata.
  run_make isolated-harnesses
  [ "$status" -eq 0 ]
  [[ "$output" == *'verified isolated harness: frost-criterion-pilot (structural)'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<metadata> <--format-version> <1> <--no-deps> <--locked> <--manifest-path>'* ]]
  [[ "$(<"$FROST_TEST_LOG")" != *'CALL <check>'* ]]

  # Structural mode still rejects a shadow path copy.
  FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/criterion-pilot","packages":[
    {"name":"frost-criterion-pilot","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/criterion-pilot/Cargo.toml",
     "dependencies":[
       {"name":"frost-stored","kind":"dev","source":null,"path":"/shadow/frost-stored"}
     ]}
  ]}' run_make isolated-harnesses
  [ "$status" -ne 0 ]
  [[ "$output" == *'instead of production manifest'* ]]

  # CHECK_CRITERION_PILOT=1 runs full resolved metadata and cargo check --all-targets.
  : >"$FROST_TEST_LOG"
  FROST_TEST_HARNESS_METADATA='{"workspace_root":"'"$frost_fixture"'/verification/criterion-pilot","packages":[
    {"name":"frost-criterion-pilot","version":"0.0.0","source":null,
     "manifest_path":"'"$frost_fixture"'/verification/criterion-pilot/Cargo.toml"},
    {"name":"frost-stored","version":"0.4.0","source":null,
     "manifest_path":"'"$frost_fixture"'/crates/frost-stored/Cargo.toml"}
  ]}' run_make isolated-harnesses CHECK_CRITERION_PILOT=1
  [ "$status" -eq 0 ]
  [[ "$output" == *'verified isolated harness: frost-criterion-pilot'$'\n'* ]]
  [[ "$(<"$FROST_TEST_LOG")" == *'<check> <--locked> <--manifest-path> <'"$frost_fixture"'/verification/criterion-pilot/Cargo.toml> <--target-dir> <target/isolated-check> <--all-targets>'* ]]
}

@test "coverage-branch, coverage-profiles, mutants-priority, and deny forward arguments and guard empty shard" {
  cat >"$frost_fixture/scripts/coverage-observe.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'COV_OBS PROFILE=<%s> ARGS=<%s>\n' "${COVERAGE_PROFILE:-}" "$*" >>"$FROST_TEST_LOG"
STUB
  cat >"$frost_fixture/scripts/mutation-baseline.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf 'MUT_BASE SHARD=<%s> ARGS=<%s>\n' "${MUTATION_SHARD:-}" "$*" >>"$FROST_TEST_LOG"
STUB
  chmod +x "$frost_fixture/scripts/coverage-observe.sh" "$frost_fixture/scripts/mutation-baseline.sh"

  run_make coverage-branch
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'COV_OBS PROFILE=<> ARGS=<branch --output-dir target/coverage --target-dir target/coverage-branch>'* ]]

  : >"$FROST_TEST_LOG"
  run_make coverage-profiles COVERAGE_PROFILE=succinct
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'COV_OBS PROFILE=<succinct> ARGS=<profiles>'* ]]

  : >"$FROST_TEST_LOG"
  run_make mutants-priority
  [ "$status" -eq 2 ]
  [[ "$output" == *'MUTATION_SHARD is required'* ]]
  [ ! -s "$FROST_TEST_LOG" ]

  : >"$FROST_TEST_LOG"
  run_make mutants-priority MUTATION_SHARD=buf
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'MUT_BASE SHARD=<buf> ARGS=<run-shard buf --output-dir target/mutants>'* ]]

  : >"$FROST_TEST_LOG"
  run_make deny
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL <deny> <--offline> <check> <licenses> <bans> <sources>' ]

  # W1-M24: Explicit advisory gate supports online default and DENY_OFFLINE=1 pre-provisioned DB mode.
  : >"$FROST_TEST_LOG"
  run_make deny-advisories
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL <deny> <check> <advisories>' ]

  : >"$FROST_TEST_LOG"
  run_make deny-advisories DENY_OFFLINE=1
  [ "$status" -eq 0 ]
  [ "$(<"$FROST_TEST_LOG")" = 'CALL <deny> <--offline> <check> <advisories>' ]

  # Default `make catalog` passes `--require-curated` and `--require-obligations` so unreviewed scaffolds or missing obligation indexes fail CI.
  : >"$FROST_TEST_LOG"
  run_make catalog
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL <run> <--locked> <--manifest-path> <verification/catalog/Cargo.toml> <--target-dir> <target/catalog> <--> <check> <--root> <.> <--require-curated> <--require-obligations>'* ]]
}

@test "bench and bench-list enforce BENCH_TAGS, FROST_BENCH_TAGS, BENCH_SCALING, raw FROST_BENCH_FILTER rejection, and bench-viz help" {
  bats_require_minimum_version 1.5.0
  setup_bench_scripts_fixture
  mkdir -p "$frost_fixture/crates/pkg-a/verification/metadata"
  cat >"$frost_fixture/crates/pkg-a/verification/metadata/bench-inventory.json" <<'JSON'
{
  "schema": "frost-bench-inventory/1",
  "targets": {
    "benches/hashed.rs": [
      {"name": "normal.ordered_map.n64.frost.lookup.hit_50", "timing": "operation"},
      {"name": "normal.ordered_map.n64.std.lookup.hit_50", "timing": "operation"},
      {"name": "scaling.ordered_map.n1000.frost.lookup.hit_50", "timing": "operation"}
    ]
  }
}
JSON
  cat >"$frost_fixture/crates/pkg-a/verification/metadata/bench-tags.json" <<'JSON'
{
  "schema": "frost-bench-tags/1",
  "package": "pkg-a",
  "targets": {
    "benches/hashed.rs": [
      {"name":"normal.ordered_map.n64.frost.lookup.hit_50","family":"ordered_map","crate":"pkg-a","op":"lookup","size":64,"role":"frost","hit_rate":50,"tier":"default","tags":["default","frost","ordered_map"]},
      {"name":"normal.ordered_map.n64.std.lookup.hit_50","family":"ordered_map","crate":"pkg-a","op":"lookup","size":64,"role":"control","hit_rate":50,"tier":"default","tags":["control","default","ordered_map"]},
      {"name":"scaling.ordered_map.n1000.frost.lookup.hit_50","family":"ordered_map","crate":"pkg-a","op":"lookup","size":1000,"role":"frost","hit_rate":50,"tier":"scaling","tags":["frost","ordered_map","scaling"]}
    ]
  }
}
JSON
  local tag_cargo="$BATS_TEST_TMPDIR/tag cargo stub"
  export FROST_TAG_STUB_META='{"workspace_members":["pkg-a-id"],"packages":[
    {"id":"pkg-a-id","name":"pkg-a","manifest_path":"'"$frost_fixture"'/crates/pkg-a/Cargo.toml",
     "targets":[{"name":"hashed","kind":["bench"],"src_path":"'"$frost_fixture"'/crates/pkg-a/benches/hashed.rs"}]}
  ]}'
  cat >"$tag_cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == -V ]]; then
  printf 'cargo 1.99.1\n'
  exit 0
fi
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' "$FROST_TAG_STUB_META"
  exit 0
fi
printf 'CALL TAGS=%s SCALING=%s PKG=%s\n' \
  "${FROST_BENCH_TAGS-<unset>}" "${FROST_BENCH_SCALING-<unset>}" "${FROST_BENCH_PKG-<unset>}" >>"$FROST_TEST_LOG"
if [[ ${1:-} == bench ]]; then
  if [[ ${FROST_BENCH_LIST:-} == 1 ]]; then
    printf 'case\tnormal.ordered_map.n64.frost.lookup.hit_50\toperation\n'
    printf 'case\tnormal.ordered_map.n64.std.lookup.hit_50\toperation\n'
    printf 'case\tscaling.ordered_map.n1000.frost.lookup.hit_50\toperation\n'
  else
    printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
    printf 'normal.ordered_map.n64.frost.lookup.hit_50,10,12.5,11.0,14.0,11.0,12.0,12.5,12.5,13.0,13.5,14.0\n'
  fi
fi
STUB
  chmod +x "$tag_cargo"

  # Raw FROST_BENCH_FILTER without BENCH_FILTER exits 2.
  FROST_BENCH_FILTER=ordered_map run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed
  [ "$status" -eq 2 ]
  [[ "$output" == *'raw FROST_BENCH_FILTER is rejected'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # Raw valid FROST_BENCH_TAGS without BENCH_TAGS exits 2 before Cargo on bench and bench-list.
  FROST_BENCH_TAGS='role=frost' run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed
  [ "$status" -eq 2 ]
  [[ "$output" == *'raw FROST_BENCH_TAGS is rejected'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  FROST_BENCH_TAGS='role=frost' run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list BENCH_PKG=pkg-a BENCH=hashed
  [ "$status" -eq 2 ]
  [[ "$output" == *'raw FROST_BENCH_TAGS is rejected'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  # Disagreement between BENCH_TAGS and FROST_BENCH_TAGS exits 2.
  FROST_BENCH_TAGS='role=control' run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed 'BENCH_TAGS=role=frost'
  [ "$status" -eq 2 ]
  [[ "$output" == *'disagrees with FROST_BENCH_TAGS'* ]]

  # Unknown tag key, interior empty '+' alternative, CRLF, and oversized u64 size exit 2 before Cargo.
  local bad_tag
  for bad_tag in 'bogus=1' 'role=frost+;family=ordered_map' 'role=frost++control' 'size=18446744073709551616' 'size=99999999999999999999999' $'role=frost\r'; do
    run "$frost_make" --no-print-directory -C "$frost_fixture" \
      "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed "BENCH_TAGS=$bad_tag"
    [ "$status" -eq 2 ]
    [ ! -e "$FROST_TEST_LOG" ]
  done

  # Zero-match tag query exits 2 before Cargo bench.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed 'BENCH_TAGS=family=hash_set'
  [ "$status" -eq 2 ]
  [[ "$output" == *'matched zero registered cases'* ]]

  # Valid tag query forwards FROST_BENCH_TAGS and FROST_BENCH_SCALING cleanly and emits allowlisted provenance.json.
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed \
    'BENCH_TAGS=family=ordered_map;no:role=control' BENCH_SCALING=1
  [ "$status" -eq 0 ]
  [[ "$(<"$FROST_TEST_LOG")" == *'CALL TAGS=family=ordered_map;no:role=control SCALING=1 PKG=pkg-a'* ]]
  local prov_files=("$frost_fixture"/target/bench-runs/run-*/provenance.json)
  [ -f "${prov_files[0]}" ]
  jq -e '
    .schema == "frost-bench-provenance/v1" and
    (.source_dirty | type == "boolean") and
    .profile == "bench" and
    .bench_pkg == "pkg-a" and
    .bench_target == "hashed" and
    (has("observed_at") | not) and
    (has("rustflags") | not) and
    (has("cargo_encoded_rustflags") | not)
  ' "${prov_files[0]}"

  # Unfiltered bench-list preserves full inventory (including scaling cases).
  : >"$FROST_TEST_LOG"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list
  [ "$status" -eq 0 ]
  [[ "$output" == *'normal.ordered_map.n64.frost.lookup.hit_50'* ]]
  [[ "$output" == *'normal.ordered_map.n64.std.lookup.hit_50'* ]]
  [[ "$output" == *'scaling.ordered_map.n1000.frost.lookup.hit_50'* ]]

  # Filtered bench-list applies the same scaling admission as timed bench (omits scaling without opt-in).
  : >"$FROST_TEST_LOG"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list 'BENCH_TAGS=family=ordered_map;role=frost'
  [ "$status" -eq 0 ]
  [[ "$output" == *'normal.ordered_map.n64.frost.lookup.hit_50'* ]]
  [[ "$output" != *'scaling.ordered_map.n1000.frost.lookup.hit_50'* ]]

  # Filtered bench-list includes scaling cases once BENCH_SCALING=1 opts in.
  : >"$FROST_TEST_LOG"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list 'BENCH_TAGS=family=ordered_map;role=frost' BENCH_SCALING=1
  [ "$status" -eq 0 ]
  [[ "$output" == *'normal.ordered_map.n64.frost.lookup.hit_50'* ]]
  [[ "$output" == *'scaling.ordered_map.n1000.frost.lookup.hit_50'* ]]

  # bench-list filters displayed rows by BENCH_TAGS.
  : >"$FROST_TEST_LOG"
  run --separate-stderr "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list 'BENCH_TAGS=role=control'
  [ "$status" -eq 0 ]
  [[ "$output" == *'normal.ordered_map.n64.std.lookup.hit_50'* ]]
  [[ "$output" != *'normal.ordered_map.n64.frost.lookup.hit_50'* ]]

  # Active BENCH_TAGS with missing bench-tags.json sidecar fails exit 2 before Cargo on BOTH bench and bench-list.
  mv "$frost_fixture/crates/pkg-a/verification/metadata/bench-tags.json" "$frost_fixture/bench-tags.bak"
  rm -f "$FROST_TEST_LOG"
  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench BENCH_PKG=pkg-a BENCH=hashed 'BENCH_TAGS=role=frost'
  [ "$status" -eq 2 ]
  [[ "$output" == *'missing bench-tags.json sidecar'* ]]
  [ ! -e "$FROST_TEST_LOG" ]

  run "$frost_make" --no-print-directory -C "$frost_fixture" \
    "SHELL=$frost_bash" "CARGO=$tag_cargo" bench-list BENCH_PKG=pkg-a BENCH=hashed 'BENCH_TAGS=role=frost'
  [ "$status" -eq 2 ]
  [[ "$output" == *'missing bench-tags.json sidecar'* ]]
  [ ! -e "$FROST_TEST_LOG" ]
  mv "$frost_fixture/bench-tags.bak" "$frost_fixture/crates/pkg-a/verification/metadata/bench-tags.json"

  # Shared host lock: timed bench waits/times out (exit 3) while lock is held, whereas bench-list proceeds.
  local held_lock="$BATS_TEST_TMPDIR/native-held.lock.d"
  "$frost_bash" "$frost_fixture/scripts/bench-lock.sh" --lock-dir "$held_lock" -- "$frost_bash" -c 'sleep 2' &
  local holder_pid=$!
  local waited=0
  while [[ ! -f $held_lock/owner && $waited -lt 20 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -f "$held_lock/owner" ]
  FROST_BENCH_LOCK_PATH="$held_lock" FROST_BENCH_LOCK_TIMEOUT=1 \
    CARGO="$tag_cargo" BENCH_PKG=pkg-a BENCH=hashed \
    run "$frost_bash" "$frost_fixture/scripts/bench-native.sh" run
  [ "$status" -eq 3 ]
  [[ "$output" == *'timed out'* ]]
  FROST_BENCH_LOCK_PATH="$held_lock" FROST_BENCH_LOCK_TIMEOUT=1 \
    CARGO="$tag_cargo" BENCH_PKG=pkg-a BENCH=hashed \
    run "$frost_bash" "$frost_fixture/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  wait "$holder_pid" || true

  # bench-quick rejects BENCH_TAGS and BENCH_SCALING=1.
  run_make bench-quick 'BENCH_TAGS=role=frost'
  [ "$status" -eq 2 ]
  run_make bench-quick BENCH_SCALING=1
  [ "$status" -eq 2 ]

  # help lists bench-viz and dry-run invokes no Cargo.
  run_make help
  [ "$status" -eq 0 ]
  [[ "$output" == *'make bench-viz'* ]]
  run_make -n bench-viz
  [ "$status" -eq 0 ]
  [[ "$output" == *'scripts/bench-visualize.py'* ]]
}

@test "bench-lock enforces mutual exclusion, race-free concurrent stale reclaim, init-grace recovery, signal exits, and reentrancy" {
  local lock_script="$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh"
  local lock_dir="$BATS_TEST_TMPDIR/quiet.lock"

  # Preserves exact non-zero exit code of wrapped command and cleans up lock.
  run "$frost_bash" "$lock_script" --lock-dir "$lock_dir" -- "$frost_bash" -c 'exit 17'
  [ "$status" -eq 17 ]
  [ ! -d "$lock_dir" ]

  # Reclaims stale lock owned by a dead PID.
  mkdir -p "$lock_dir"
  printf 'pid=999999\nstarted_epoch=1\n' >"$lock_dir/owner"
  run "$frost_bash" "$lock_script" --lock-dir "$lock_dir" --timeout 5 -- "$frost_bash" -c 'printf ok'
  [ "$status" -eq 0 ]
  [[ "$output" == *'ok'* ]]
  [ ! -d "$lock_dir" ]

  # Concurrent waiters reclaiming ONE dead-PID stale lock must NEVER overlap or delete winner's lock.
  local race_lock="$BATS_TEST_TMPDIR/race.lock.d"
  local active_flag="$BATS_TEST_TMPDIR/race.active"
  local overlap_log="$BATS_TEST_TMPDIR/race.overlap"
  local events_log="$BATS_TEST_TMPDIR/race.events"
  mkdir -p "$race_lock"
  printf 'pid=999999\ntoken=dead-token\nstarted_epoch=1\n' >"$race_lock/owner"

  local worker_script="$BATS_TEST_TMPDIR/race-worker.sh"
  cat >"$worker_script" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
id=$1
active_flag=$2
overlap_log=$3
events_log=$4
if ! mkdir "$active_flag" 2>/dev/null; then
  printf 'OVERLAP:%s\n' "$id" >>"$overlap_log"
  exit 99
fi
printf 'ENTER:%s\n' "$id" >>"$events_log"
sleep 0.4
printf 'EXIT:%s\n' "$id" >>"$events_log"
rmdir "$active_flag"
STUB
  chmod +x "$worker_script"

  "$frost_bash" "$lock_script" --lock-dir "$race_lock" --timeout 10 -- "$frost_bash" "$worker_script" w1 "$active_flag" "$overlap_log" "$events_log" &
  local p1=$!
  "$frost_bash" "$lock_script" --lock-dir "$race_lock" --timeout 10 -- "$frost_bash" "$worker_script" w2 "$active_flag" "$overlap_log" "$events_log" &
  local p2=$!
  "$frost_bash" "$lock_script" --lock-dir "$race_lock" --timeout 10 -- "$frost_bash" "$worker_script" w3 "$active_flag" "$overlap_log" "$events_log" &
  local p3=$!
  wait "$p1"
  local rc1=$?
  wait "$p2"
  local rc2=$?
  wait "$p3"
  local rc3=$?
  [ "$rc1" -eq 0 ]
  [ "$rc2" -eq 0 ]
  [ "$rc3" -eq 0 ]
  [ ! -e "$overlap_log" ]
  [ "$(wc -l <"$events_log")" -eq 6 ]
  [ ! -d "$race_lock" ]

  # Interrupted initialization (lock dir with missing owner file) is reclaimed after init grace window.
  local orphan_lock="$BATS_TEST_TMPDIR/orphan.lock.d"
  mkdir -p "$orphan_lock"
  FROST_BENCH_LOCK_INIT_GRACE_SECS=1 run "$frost_bash" "$lock_script" --lock-dir "$orphan_lock" --timeout 5 -- "$frost_bash" -c 'printf recovered'
  [ "$status" -eq 0 ]
  [[ "$output" == *'recovered'* ]]
  [ ! -d "$orphan_lock" ]

  # Reentrant FROST_BENCH_LOCK_HELD passes through without deadlocking and keeps outer lock intact.
  local reent_lock="$BATS_TEST_TMPDIR/reent.lock.d"
  # shellcheck disable=SC2016 # Expansion intentionally runs inside child bash -c.
  run "$frost_bash" "$lock_script" --lock-dir "$reent_lock" -- \
    "$frost_bash" "$lock_script" --lock-dir "$reent_lock" --timeout 1 -- \
    "$frost_bash" -c 'test -n "$FROST_BENCH_LOCK_HELD" && test -d "$1" && printf nested_ok' _ "$reent_lock"
  [ "$status" -eq 0 ]
  [[ "$output" == *'nested_ok'* ]]
  [ ! -d "$reent_lock" ]

  # Forged/stale FROST_BENCH_LOCK_HELD or mismatched FROST_BENCH_LOCK_HELD_DIR MUST NOT bypass lock acquisition.
  local forged_lock="$BATS_TEST_TMPDIR/forged.lock.d"
  "$frost_bash" "$lock_script" --lock-dir "$forged_lock" -- "$frost_bash" -c 'sleep 3' &
  local forged_holder=$!
  local fwait=0
  while [[ ! -f $forged_lock/owner && $fwait -lt 30 ]]; do
    sleep 0.1
    fwait=$((fwait + 1))
  done
  [ -f "$forged_lock/owner" ]
  FROST_BENCH_LOCK_HELD="forged-token" FROST_BENCH_LOCK_HELD_DIR="$forged_lock" \
    run "$frost_bash" "$lock_script" --lock-dir "$forged_lock" --timeout 1 -- "$frost_bash" -c 'printf nope'
  [ "$status" -eq 3 ]
  FROST_BENCH_LOCK_HELD="forged-token" FROST_BENCH_LOCK_HELD_DIR="$BATS_TEST_TMPDIR/other.lock.d" \
    run "$frost_bash" "$lock_script" --lock-dir "$forged_lock" --timeout 1 -- "$frost_bash" -c 'printf nope'
  [ "$status" -eq 3 ]
  wait "$forged_holder" || true
  [ ! -d "$forged_lock" ]

  # Live holder blocks second caller until timeout (exit 3), and TERM/INT during wait exit 143/130 promptly.
  "$frost_bash" "$lock_script" --lock-dir "$lock_dir" -- "$frost_bash" -c 'sleep 4' &
  local holder_pid=$!
  local waited=0
  while [[ ! -f $lock_dir/owner && $waited -lt 20 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -f "$lock_dir/owner" ]

  run "$frost_bash" "$lock_script" --lock-dir "$lock_dir" --timeout 1 -- "$frost_bash" -c 'printf nope'
  [ "$status" -eq 3 ]
  [[ "$output" == *'timed out'* ]]

  # TERM during lock wait exits 143 promptly without waiting for timeout.
  "$frost_bash" "$lock_script" --lock-dir "$lock_dir" --timeout 60 -- "$frost_bash" -c 'printf nope' >/dev/null 2>&1 &
  local term_pid=$!
  sleep 0.3
  kill -TERM "$term_pid"
  local term_rc=0
  if wait "$term_pid"; then term_rc=0; else term_rc=$?; fi
  [ "$term_rc" -eq 143 ]

  # INT during lock wait exits 130 promptly (restore SIGINT from non-interactive '&' SIG_IGN via python3).
  "${PYTHON:-python3}" -I -c 'import os, signal, sys; signal.signal(signal.SIGINT, signal.SIG_DFL); os.execvp(sys.argv[1], sys.argv[1:])' \
    "$frost_bash" "$lock_script" --lock-dir "$lock_dir" --timeout 60 -- "$frost_bash" -c 'printf nope' >/dev/null 2>&1 &
  local int_pid=$!
  sleep 0.4
  kill -INT "$int_pid"
  local int_rc=0
  if wait "$int_pid"; then int_rc=0; else int_rc=$?; fi
  [ "$int_rc" -eq 130 ]

  # Waiter signals must never remove live holder's lock.
  [ -f "$lock_dir/owner" ]
  wait "$holder_pid" || true
  [ ! -d "$lock_dir" ]

  # TERM delivered while holding the lock forwards TERM, waits for child exit before releasing lock, and exits 143.
  local hold_term_lock="$BATS_TEST_TMPDIR/hold-term.lock.d"
  local child_log="$BATS_TEST_TMPDIR/hold-term.log"
  local child_script="$BATS_TEST_TMPDIR/hold-term-child.sh"
  cat >"$child_script" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
lock_dir=$1
log_file=$2
# shellcheck disable=SC2329 # Invoked via TERM trap.
on_term() {
  sleep 0.2
  if [[ -d $lock_dir ]]; then
    printf 'lock_held_until_child_exit\n' >"$log_file"
  else
    printf 'lock_released_early\n' >"$log_file"
  fi
  exit 0
}
trap on_term TERM
printf 'ready\n' >"${log_file}.ready"
while true; do
  sleep 0.1
done
STUB
  chmod +x "$child_script"
  "$frost_bash" "$lock_script" --lock-dir "$hold_term_lock" -- "$frost_bash" "$child_script" "$hold_term_lock" "$child_log" >/dev/null 2>&1 &
  local hold_term_pid=$!
  waited=0
  while [[ ! -f "${child_log}.ready" && $waited -lt 30 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -f "${child_log}.ready" ]
  kill -TERM "$hold_term_pid"
  local hold_term_rc=0
  if wait "$hold_term_pid"; then hold_term_rc=0; else hold_term_rc=$?; fi
  [ "$hold_term_rc" -eq 143 ]
  [ "$(<"$child_log")" = 'lock_held_until_child_exit' ]
  [ ! -d "$hold_term_lock" ]

  # INT delivered while holding the lock terminates the child promptly, releases the lock, and exits 130.
  local hold_int_lock="$BATS_TEST_TMPDIR/hold-int.lock.d"
  local int_child_pidfile="$BATS_TEST_TMPDIR/hold-int.child.pid"
  local int_child_script="$BATS_TEST_TMPDIR/hold-int-child.sh"
  cat >"$int_child_script" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$$" >"$1"
exec sleep 30
STUB
  chmod +x "$int_child_script"
  "${PYTHON:-python3}" -I -c 'import os, signal, sys; signal.signal(signal.SIGINT, signal.SIG_DFL); os.execvp(sys.argv[1], sys.argv[1:])' \
    "$frost_bash" "$lock_script" --lock-dir "$hold_int_lock" -- "$frost_bash" "$int_child_script" "$int_child_pidfile" >/dev/null 2>&1 &
  local hold_int_pid=$!
  waited=0
  while [[ ! -s $int_child_pidfile && $waited -lt 30 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$int_child_pidfile" ]
  local inner_pid=''
  inner_pid=$(<"$int_child_pidfile")
  kill -INT "$hold_int_pid"
  local hold_int_rc=0
  if wait "$hold_int_pid"; then hold_int_rc=0; else hold_int_rc=$?; fi
  [ "$hold_int_rc" -eq 130 ]
  [ ! -d "$hold_int_lock" ]
  run kill -0 "$inner_pid"
  [ "$status" -ne 0 ]

  # Non-exec shell with a live foreground grandchild: TERM kills the entire
  # process group and waits until the grandchild is dead BEFORE a waiting
  # second caller enters or lock_dir is removed.
  local gc_lock="$BATS_TEST_TMPDIR/grandchild-term.lock.d"
  local gc_pidfile="$BATS_TEST_TMPDIR/grandchild-term.pid"
  local gc_waiter_out="$BATS_TEST_TMPDIR/grandchild-term.waiter"
  local gc_script="$BATS_TEST_TMPDIR/grandchild-term.sh"
  cat >"$gc_script" <<'STUB'
#!/usr/bin/env bash
"${PYTHON:-python3}" -I -c 'import os, sys, time; open(sys.argv[1], "w").write(str(os.getpid()) + "\n"); time.sleep(30)' "$1"
:
STUB
  chmod +x "$gc_script"
  "$frost_bash" "$lock_script" --lock-dir "$gc_lock" -- "$frost_bash" "$gc_script" "$gc_pidfile" >/dev/null 2>&1 &
  local gc_sup_pid=$!
  waited=0
  while [[ ! -s $gc_pidfile && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$gc_pidfile" ]
  local gc_pid=''
  gc_pid=$(<"$gc_pidfile")
  run kill -0 "$gc_pid"
  [ "$status" -eq 0 ]
  # Start a waiting second caller that asserts grandchild is already dead on entry.
  # shellcheck disable=SC2016
  "$frost_bash" "$lock_script" --lock-dir "$gc_lock" --timeout 10 -- \
    "$frost_bash" -c 'if kill -0 "$1" 2>/dev/null; then printf alive >"$2"; else printf dead_before_entry >"$2"; fi' \
    _ "$gc_pid" "$gc_waiter_out" >/dev/null 2>&1 &
  local gc_waiter_pid=$!
  sleep 0.2
  kill -TERM "$gc_sup_pid"
  local gc_sup_rc=0
  if wait "$gc_sup_pid"; then gc_sup_rc=0; else gc_sup_rc=$?; fi
  [ "$gc_sup_rc" -eq 143 ]
  wait "$gc_waiter_pid"
  [ "$(<"$gc_waiter_out")" = 'dead_before_entry' ]
  [ ! -d "$gc_lock" ]

  # Supervisor SIGKILL crash protection: inherited flock_fd keeps the kernel
  # lock held until the surviving grandchild finishes, blocking a second caller.
  local kill_lock="$BATS_TEST_TMPDIR/grandchild-sigkill.lock.d"
  local kill_ready="$BATS_TEST_TMPDIR/grandchild-sigkill.ready"
  local kill_done="$BATS_TEST_TMPDIR/grandchild-sigkill.done"
  local kill_waiter_out="$BATS_TEST_TMPDIR/grandchild-sigkill.waiter"
  local kill_script="$BATS_TEST_TMPDIR/grandchild-sigkill.sh"
  cat >"$kill_script" <<'STUB'
#!/usr/bin/env bash
"${PYTHON:-python3}" -I -c 'import sys, time; open(sys.argv[1], "w").write("ready\n"); time.sleep(1.2); open(sys.argv[2], "w").write("done\n")' "$1" "$2"
:
STUB
  chmod +x "$kill_script"
  "$frost_bash" "$lock_script" --lock-dir "$kill_lock" -- "$frost_bash" "$kill_script" "$kill_ready" "$kill_done" >/dev/null 2>&1 &
  local kill_sup_pid=$!
  waited=0
  while [[ ! -s $kill_ready && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$kill_ready" ]
  # Start a waiting second caller, then SIGKILL the supervisor while grandchild sleeps.
  # shellcheck disable=SC2016
  "$frost_bash" "$lock_script" --lock-dir "$kill_lock" --timeout 10 -- \
    "$frost_bash" -c 'if [[ -s $1 ]]; then printf entered_after_grandchild >"$2"; else printf overlap_while_grandchild_alive >"$2"; fi' \
    _ "$kill_done" "$kill_waiter_out" >/dev/null 2>&1 &
  local kill_waiter_pid=$!
  sleep 0.2
  kill -KILL "$kill_sup_pid"
  wait "$kill_sup_pid" || true
  wait "$kill_waiter_pid"
  [ "$(<"$kill_waiter_out")" = 'entered_after_grandchild' ]
  [ ! -d "$kill_lock" ]

  # Reused live PID in an orphaned flock-v1 owner file under an unheld flock is reclaimed immediately.
  local reused_lock="$BATS_TEST_TMPDIR/reused-pid.lock.d"
  mkdir -p "$reused_lock"
  printf 'pid=%s\ntoken=reused-token\nstarted_epoch=%s\nprotocol=flock-v1\n' "$$" "$(date -u '+%s')" >"$reused_lock/owner"
  run "$frost_bash" "$lock_script" --lock-dir "$reused_lock" --timeout 3 -- "$frost_bash" -c 'printf reclaimed_reused'
  [ "$status" -eq 0 ]
  [[ "$output" == *'reclaimed_reused'* ]]
  [ ! -d "$reused_lock" ]

  # Fresh AND aged live-PID owner files WITHOUT protocol=flock-v1 (legacy mkdir holder)
  # are NEVER reclaimed regardless of age (both time out with exit 3 and leave owner intact).
  local legacy_lock="$BATS_TEST_TMPDIR/legacy-pid.lock.d"
  mkdir -p "$legacy_lock"
  printf 'pid=%s\ntoken=legacy-token\nstarted_epoch=%s\n' "$$" "$(date -u '+%s')" >"$legacy_lock/owner"
  run "$frost_bash" "$lock_script" --lock-dir "$legacy_lock" --timeout 1 -- "$frost_bash" -c 'printf must_not_run'
  [ "$status" -eq 3 ]
  [[ "$output" != *'must_not_run'* ]]
  [ -f "$legacy_lock/owner" ]
  rm -rf "$legacy_lock"

  local aged_legacy_lock="$BATS_TEST_TMPDIR/aged-legacy-pid.lock.d"
  mkdir -p "$aged_legacy_lock"
  printf 'pid=%s\ntoken=aged-legacy-token\nstarted_epoch=1\n' "$$" >"$aged_legacy_lock/owner"
  run "$frost_bash" "$lock_script" --lock-dir "$aged_legacy_lock" --stale-seconds 1 --timeout 1 -- "$frost_bash" -c 'printf must_not_run'
  [ "$status" -eq 3 ]
  [[ "$output" != *'must_not_run'* ]]
  [ -f "$aged_legacy_lock/owner" ]
  grep -Fq 'token=aged-legacy-token' "$aged_legacy_lock/owner"
  rm -rf "$aged_legacy_lock"

  # Single incoming SIGTERM is forwarded to the child process group exactly once (no duplicate delivery).
  local one_lock="$BATS_TEST_TMPDIR/one-term.lock.d"
  local one_ready="$BATS_TEST_TMPDIR/one-term.ready"
  local one_count="$BATS_TEST_TMPDIR/one-term.count"
  local one_script="$BATS_TEST_TMPDIR/one-term.sh"
  cat >"$one_script" <<'STUB'
#!/usr/bin/env bash
ready_file=$1
count_file=$2
count=0
on_term() {
  count=$((count + 1))
  printf '%s\n' "$count" >"$count_file"
}
trap on_term TERM
sleep 120 &
sp=$!
printf '%s %s\n' "$$" "$sp" >"$ready_file"
while [[ $count -eq 0 ]]; do
  wait "$sp" 2>/dev/null || true
done
sleep 0.25 &
sp2=$!
wait "$sp2" 2>/dev/null || true
kill -KILL "$sp" 2>/dev/null || true
wait "$sp" 2>/dev/null || true
STUB
  chmod +x "$one_script"
  FROST_BENCH_LOCK_TERM_GRACE_SECS=10 "$frost_bash" "$lock_script" --lock-dir "$one_lock" -- "$frost_bash" "$one_script" "$one_ready" "$one_count" >/dev/null 2>&1 &
  local one_sup_pid=$!
  frost_bg_pids+=("$one_sup_pid")
  waited=0
  while [[ ! -s $one_ready && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$one_ready" ]
  local one_pgid=''
  local one_gc_pid=''
  read -r one_pgid one_gc_pid <"$one_ready"
  frost_bg_pgids+=("$one_pgid")
  kill -TERM "$one_sup_pid"
  waited=0
  while kill -0 "$one_sup_pid" 2>/dev/null && [[ $waited -lt 80 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  if [[ $waited -ge 80 ]]; then
    kill -KILL -- "-$one_pgid" 2>/dev/null || true
    kill -KILL "$one_sup_pid" 2>/dev/null || true
    wait "$one_sup_pid" 2>/dev/null || true
    frost_bg_pgids=()
    frost_bg_pids=()
    false
  fi
  local one_rc=0
  if wait "$one_sup_pid"; then one_rc=0; else one_rc=$?; fi
  frost_bg_pgids=()
  frost_bg_pids=()
  [ "$one_rc" -eq 143 ]
  [ ! -d "$one_lock" ]
  run kill -0 "$one_gc_pid"
  [ "$status" -ne 0 ]
  [ "$(<"$one_count")" = '1' ]

  # Descendant signal delivery: when the wrapped leader exits immediately on SIGTERM while a
  # descendant handles cleanup, post-reap drain MUST NOT send a duplicate SIGTERM (count == 1).
  local desc_lock="$BATS_TEST_TMPDIR/desc-term.lock.d"
  local desc_ready="$BATS_TEST_TMPDIR/desc-term.ready"
  local desc_count="$BATS_TEST_TMPDIR/desc-term.count"
  local desc_leader="$BATS_TEST_TMPDIR/desc-leader.sh"
  local desc_child="$BATS_TEST_TMPDIR/desc-child.sh"
  cat >"$desc_child" <<'STUB'
#!/usr/bin/env bash
ready_file=$1
count_file=$2
leader_pgid=$3
count=0
on_term() {
  count=$((count + 1))
  printf '%s\n' "$count" >"$count_file"
}
trap on_term TERM
sleep 120 &
sp=$!
printf '%s %s\n' "$leader_pgid" "$sp" >"$ready_file"
while [[ $count -eq 0 ]]; do
  wait "$sp" 2>/dev/null || true
done
sleep 0.35 &
sp2=$!
wait "$sp2" 2>/dev/null || true
kill -KILL "$sp" 2>/dev/null || true
wait "$sp" 2>/dev/null || true
STUB
  cat >"$desc_leader" <<'STUB'
#!/usr/bin/env bash
ready_file=$1
count_file=$2
child_script=$3
trap 'exit 0' TERM
"$FROST_DESC_BASH" "$child_script" "$ready_file" "$count_file" "$$" &
sleep 120 &
sp=$!
wait "$sp" 2>/dev/null || true
STUB
  chmod +x "$desc_child" "$desc_leader"
  FROST_DESC_BASH="$frost_bash" FROST_BENCH_LOCK_TERM_GRACE_SECS=10 \
    "$frost_bash" "$lock_script" --lock-dir "$desc_lock" -- "$frost_bash" "$desc_leader" "$desc_ready" "$desc_count" "$desc_child" >/dev/null 2>&1 &
  local desc_sup_pid=$!
  frost_bg_pids+=("$desc_sup_pid")
  waited=0
  while [[ ! -s $desc_ready && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$desc_ready" ]
  local desc_pgid=''
  local desc_gc_pid=''
  read -r desc_pgid desc_gc_pid <"$desc_ready"
  frost_bg_pgids+=("$desc_pgid")
  kill -TERM "$desc_sup_pid"
  waited=0
  while kill -0 "$desc_sup_pid" 2>/dev/null && [[ $waited -lt 80 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  if [[ $waited -ge 80 ]]; then
    kill -KILL -- "-$desc_pgid" 2>/dev/null || true
    kill -KILL "$desc_sup_pid" 2>/dev/null || true
    wait "$desc_sup_pid" 2>/dev/null || true
    frost_bg_pgids=()
    frost_bg_pids=()
    false
  fi
  local desc_rc=0
  if wait "$desc_sup_pid"; then desc_rc=0; else desc_rc=$?; fi
  frost_bg_pgids=()
  frost_bg_pids=()
  [ "$desc_rc" -eq 143 ]
  [ ! -d "$desc_lock" ]
  run kill -0 "$desc_gc_pid"
  [ "$status" -ne 0 ]
  [ "$(<"$desc_count")" = '1' ]

  # Escalation: a process group ignoring TERM is killed with SIGKILL after the grace window,
  # leaving no surviving grandchild and zero Python tracebacks (bounded watchdog < 8s vs 120s child sleep).
  local esc_lock="$BATS_TEST_TMPDIR/esc.lock.d"
  local esc_ready="$BATS_TEST_TMPDIR/esc.ready"
  local esc_err="$BATS_TEST_TMPDIR/esc.stderr"
  local esc_script="$BATS_TEST_TMPDIR/esc-ignore.sh"
  cat >"$esc_script" <<'STUB'
#!/usr/bin/env bash
trap '' TERM
sleep 120 &
printf '%s %s\n' "$$" "$!" >"$1"
wait
STUB
  chmod +x "$esc_script"
  FROST_BENCH_LOCK_TERM_GRACE_SECS=1 "$frost_bash" "$lock_script" --lock-dir "$esc_lock" -- "$frost_bash" "$esc_script" "$esc_ready" >/dev/null 2>"$esc_err" &
  local esc_sup_pid=$!
  frost_bg_pids+=("$esc_sup_pid")
  waited=0
  while [[ ! -s $esc_ready && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$esc_ready" ]
  local esc_pgid=''
  local esc_gc_pid=''
  read -r esc_pgid esc_gc_pid <"$esc_ready"
  frost_bg_pgids+=("$esc_pgid")
  kill -TERM "$esc_sup_pid"
  waited=0
  while kill -0 "$esc_sup_pid" 2>/dev/null && [[ $waited -lt 80 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  if [[ $waited -ge 80 ]]; then
    kill -KILL -- "-$esc_pgid" 2>/dev/null || true
    kill -KILL "$esc_sup_pid" 2>/dev/null || true
    wait "$esc_sup_pid" 2>/dev/null || true
    frost_bg_pgids=()
    frost_bg_pids=()
    false
  fi
  local esc_rc=0
  if wait "$esc_sup_pid"; then esc_rc=0; else esc_rc=$?; fi
  frost_bg_pgids=()
  frost_bg_pids=()
  [ "$esc_rc" -eq 143 ]
  [ ! -d "$esc_lock" ]
  run kill -0 "$esc_gc_pid"
  [ "$status" -ne 0 ]
  run grep -Fq 'Traceback' "$esc_err"
  [ "$status" -ne 0 ]

  # Rapid double SIGTERM escalates immediately to SIGKILL well before the 30s grace window.
  local dbl_lock="$BATS_TEST_TMPDIR/dbl-term.lock.d"
  local dbl_ready="$BATS_TEST_TMPDIR/dbl-term.ready"
  local dbl_err="$BATS_TEST_TMPDIR/dbl-term.stderr"
  FROST_BENCH_LOCK_TERM_GRACE_SECS=30 "$frost_bash" "$lock_script" --lock-dir "$dbl_lock" -- "$frost_bash" "$esc_script" "$dbl_ready" >/dev/null 2>"$dbl_err" &
  local dbl_sup_pid=$!
  frost_bg_pids+=("$dbl_sup_pid")
  waited=0
  while [[ ! -s $dbl_ready && $waited -lt 40 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -s "$dbl_ready" ]
  local dbl_pgid=''
  local dbl_gc_pid=''
  read -r dbl_pgid dbl_gc_pid <"$dbl_ready"
  frost_bg_pgids+=("$dbl_pgid")
  kill -TERM "$dbl_sup_pid"
  sleep 0.05
  kill -TERM "$dbl_sup_pid" 2>/dev/null || true
  waited=0
  while kill -0 "$dbl_sup_pid" 2>/dev/null && [[ $waited -lt 80 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  if [[ $waited -ge 80 ]]; then
    kill -KILL -- "-$dbl_pgid" 2>/dev/null || true
    kill -KILL "$dbl_sup_pid" 2>/dev/null || true
    wait "$dbl_sup_pid" 2>/dev/null || true
    frost_bg_pgids=()
    frost_bg_pids=()
    false
  fi
  local dbl_rc=0
  if wait "$dbl_sup_pid"; then dbl_rc=0; else dbl_rc=$?; fi
  frost_bg_pgids=()
  frost_bg_pids=()
  [ "$dbl_rc" -eq 143 ]
  [ ! -d "$dbl_lock" ]
  run kill -0 "$dbl_gc_pid"
  [ "$status" -ne 0 ]
  run grep -Fq 'Traceback' "$dbl_err"
  [ "$status" -ne 0 ]

  # Default lock path is stable across differing TMPDIR values (never process-varying TMPDIR).
  local host_uid=''
  host_uid=$(id -u)
  local default_expected="/tmp/frost-bench-host-${host_uid}.lock.d"
  if [[ ! -d $default_expected ]]; then
    (
      unset FROST_BENCH_LOCK_DIR FROST_BENCH_LOCK_PATH FROST_BENCH_LOCK_HELD FROST_BENCH_LOCK_HELD_DIR
      TMPDIR="$BATS_TEST_TMPDIR/tmpA" "$frost_bash" "$lock_script" -- "$frost_bash" -c 'sleep 2'
    ) &
    local def_holder=$!
    waited=0
    while [[ ! -f $default_expected/owner && $waited -lt 20 ]]; do
      sleep 0.1
      waited=$((waited + 1))
    done
    [ -f "$default_expected/owner" ]
    run env -u FROST_BENCH_LOCK_DIR -u FROST_BENCH_LOCK_PATH -u FROST_BENCH_LOCK_HELD -u FROST_BENCH_LOCK_HELD_DIR \
      TMPDIR="$BATS_TEST_TMPDIR/tmpB" "$frost_bash" "$lock_script" --timeout 1 -- "$frost_bash" -c 'printf nope'
    wait "$def_holder" || true
    [ "$status" -eq 3 ]
    [[ "$output" == *"$default_expected"* ]]
  fi
}

@test "bench-baab interleaves BAAB rounds, propagates selected bash, checks control stability, and writes unified TSV ledger" {
  local baab_script="$BATS_TEST_DIRNAME/../../scripts/bench-baab.sh"
  local work="$BATS_TEST_TMPDIR/baab"
  mkdir -p "$work"
  local lock_dir="$work/baab.lock"
  local seq_log="$work/seq.log"
  local sha_a='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
  local sha_b='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'

  cat >"$work/before_bin" <<'STUB'
#!/usr/bin/env bash
printf 'before\n' >>"$BAAB_SEQ_LOG"
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505\n'
STUB
  cat >"$work/after_fast" <<'STUB'
#!/usr/bin/env bash
printf 'after\n' >>"$BAAB_SEQ_LOG"
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,502.0,498.0,506.0,498,500,502,502,504,505,506\n'
STUB
  cat >"$work/after_drift" <<'STUB'
#!/usr/bin/env bash
printf 'after_drift\n' >>"$BAAB_SEQ_LOG"
printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
printf 'normal.ordered_map.n4096.frost.lookup.hit_50,100,700.0,695.0,705.0,695,698,700,700,702,704,705\n'
printf 'normal.ordered_map.n4096.std.lookup.hit_50,100,650.0,645.0,655.0,645,648,650,650,652,654,655\n'
STUB
  chmod +x "$work/before_bin" "$work/after_fast" "$work/after_drift"

  # KEEP case with strict BAAB order (before -> after -> after -> before) and unified TSV row.
  FROST_TEST_BASH="$frost_bash" FROST_BENCH_LOCK_DIR="$lock_dir" BAAB_SEQ_LOG="$seq_log" run "$frost_bash" "$baab_script" \
    --before-bin "$work/before_bin" --after-bin "$work/after_fast" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --no-guardrails \
    --rounds 1 --aa-noise-pct 2.0 \
    --out-dir "$work/out-keep" --tsv "$work/results.tsv" \
    --iter 1 --hyp-id H-N3a --bead-id frost-9fn.2 --base-sha "$sha_a" --cand-sha "$sha_b" \
    --bench-target hashed_collections --notes 'branchless lower bound'
  [ "$status" -eq 0 ]
  [ "$(<"$seq_log")" = $'before\nafter\nafter\nbefore' ]
  jq -e '.decision == "KEEP" and .speedup_ratio > 1.4 and .all_pairs_exceed_noise == true and (.primary_pairs | length == 2) and (.before_bin_sha256 | length == 64)' "$work/out-keep/baab-summary.json"
  [ "$(wc -l <"$work/results.tsv")" -eq 2 ]
  grep -Fq $'iter\thyp_id\tbead_id\tbase_sha\tcand_sha\tdecision\tbench_target\tprimary_case\trounds\taa_noise_pct\tbefore_ns\tafter_ns\tspeedup_ratio\tallocs_before_after\tbytes_before_after\tworst_guardrail_and_delta\tnotes' "$work/results.tsv"

  # Control drift > aa_noise_pct blocks the run (exit 4, decision BLOCKED).
  FROST_TEST_BASH="$frost_bash" FROST_BENCH_LOCK_DIR="$lock_dir" BAAB_SEQ_LOG="$seq_log" run "$frost_bash" "$baab_script" \
    --before-bin "$work/before_bin" --after-bin "$work/after_drift" \
    --primary-case normal.ordered_map.n4096.frost.lookup.hit_50 \
    --control-case normal.ordered_map.n4096.std.lookup.hit_50 \
    --no-guardrails \
    --rounds 1 --aa-noise-pct 2.0 \
    --out-dir "$work/out-drift" --tsv "$work/results.tsv" \
    --iter 2 --hyp-id H-N3b --bead-id frost-9fn.2 --base-sha "$sha_b"
  [ "$status" -eq 4 ]
  jq -e '.decision == "BLOCKED"' "$work/out-drift/baab-summary.json"
  [ "$(wc -l <"$work/results.tsv")" -eq 3 ]
}

@test "bench-native unifies cold-cache LLC admission across list/run, locks build-capable list, and fails closed on malformed sidecars" {
  local work="$BATS_TEST_TMPDIR/native-cold-sidecar"
  mkdir -p "$work/scripts" "$work/crates/frost-int/verification/metadata" "$work/crates/frost-bad/verification/metadata"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-native.sh" "$work/scripts/bench-native.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-lock.sh" "$work/scripts/bench-lock.sh"
  cp "$BATS_TEST_DIRNAME/../../scripts/bench-selector.sh" "$work/scripts/bench-selector.sh"
  chmod +x "$work/scripts/bench-native.sh" "$work/scripts/bench-lock.sh" "$work/scripts/bench-selector.sh"

  cat >"$work/crates/frost-int/verification/metadata/bench-inventory.json" <<'JSON'
{"schema":"frost-bench-inventory/1","targets":{"benches/ranked.rs":[
  {"name":"ranked.warm_get","timing":"operation"},
  {"name":"ranked.cold_get","timing":"operation"}
]}}
JSON
  cat >"$work/crates/frost-int/verification/metadata/bench-tags.json" <<'JSON'
{"schema":"frost-bench-tags/1","package":"frost-int","targets":{"benches/ranked.rs":[
  {"name":"ranked.warm_get","family":"ranked","crate":"frost-int","op":"get","size":null,"role":"frost","hit_rate":null,"tier":"default","tags":["default","frost","ranked"]},
  {"name":"ranked.cold_get","family":"ranked","crate":"frost-int","op":"get","size":null,"role":"frost","hit_rate":null,"tier":"cold","tags":["cold","frost","ranked"]}
]}}
JSON
  # Second package has intentionally malformed bench-tags.json.
  printf '{not valid json\n' >"$work/crates/frost-bad/verification/metadata/bench-tags.json"

  cat >"$work/cargo-stub" <<STUB
#!/usr/bin/env bash
set -euo pipefail
case "\${1:-}" in
  metadata)
    printf '{"packages":[{"name":"frost-int","manifest_path":"%s/crates/frost-int/Cargo.toml","targets":[{"name":"ranked","kind":["bench"],"src_path":"%s/crates/frost-int/benches/ranked.rs"}]},{"name":"frost-bad","manifest_path":"%s/crates/frost-bad/Cargo.toml","targets":[{"name":"bad","kind":["bench"],"src_path":"%s/crates/frost-bad/benches/bad.rs"}]}]}\n' "$work" "$work" "$work" "$work"
    ;;
  bench)
    if [[ \${FROST_BENCH_LIST:-0} == 1 ]]; then
      printf 'case\tranked.warm_get\toperation\n'
      printf 'case\tranked.cold_get\toperation\n'
      exit 0
    fi
    printf 'case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns\n'
    if [[ \${FROST_BENCH_TAGS:-} == *tier=cold* ]]; then
      printf 'ranked.cold_get,10,50.0,49.0,51.0,49,50,50,50,50,51,51\n'
    else
      printf 'ranked.warm_get,10,10.0,9.0,11.0,9,10,10,10,10,11,11\n'
      if [[ -n \${FROST_BENCH_LLC_BYTES:-} ]]; then
        printf 'ranked.cold_get,10,50.0,49.0,51.0,49,50,50,50,50,51,51\n'
      fi
    fi
    ;;
  run)
    exit 0
    ;;
esac
STUB
  chmod +x "$work/cargo-stub"

  local lock_dir="$work/shared.lock.d"

  # Filtered list with tier=cold and unset FROST_BENCH_LLC_BYTES MUST NOT advertise cold cases (exits 2).
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=cold" FROST_BENCH_LLC_BYTES="" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 2 ]

  # Filtered list with whitespace-padded and signed FROST_BENCH_LLC_BYTES ("+65536", "\t +00065536 \r\n")
  # admits cold_get (matching Rust raw.trim().parse::<usize>()).
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=cold" FROST_BENCH_LLC_BYTES="  65536  " \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.cold_get'* ]]
  [[ "$output" != *'ranked.warm_get'* ]]

  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=cold" FROST_BENCH_LLC_BYTES="+65536" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.cold_get'* ]]
  [[ "$output" != *'ranked.warm_get'* ]]

  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=cold" FROST_BENCH_LLC_BYTES=$'\t\v\f+00065536\r\n' \
    run "$frost_bash" "$work/scripts/bench-native.sh" run
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.cold_get,10,'* ]]

  # Explicit warm-or-cold tag selection (tier=default+cold) without valid LLC exits 2
  # in BOTH filtered bench-list and timed bench preflight (matching Rust ColdCacheGate).
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=default+cold" FROST_BENCH_LLC_BYTES="" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 2 ]
  [[ "$output" == *'FROST_BENCH_LLC_BYTES >= 65536'* ]]

  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=default+cold" FROST_BENCH_LLC_BYTES="" \
    run "$frost_bash" "$work/scripts/bench-native.sh" run
  [ "$status" -eq 2 ]
  [[ "$output" == *'FROST_BENCH_LLC_BYTES >= 65536'* ]]

  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_TAGS="tier=default+cold" FROST_BENCH_LLC_BYTES="+65536" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.warm_get'* ]]
  [[ "$output" == *'ranked.cold_get'* ]]

  # Warm + cold filter with unset LLC emits only warm_get; with padded LLC emits both warm_get and cold_get.
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_FILTER="ranked." FROST_BENCH_LLC_BYTES="" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.warm_get'* ]]
  [[ "$output" != *'ranked.cold_get'* ]]

  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    BENCH_FILTER="ranked." FROST_BENCH_LLC_BYTES="  65536  " \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.warm_get'* ]]
  [[ "$output" == *'ranked.cold_get'* ]]

  # Unfiltered full inventory listing stays independent of LLC admission and lists both warm and cold cases.
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_PKG="frost-int" BENCH="ranked" \
    FROST_BENCH_LLC_BYTES="" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 0 ]
  [[ "$output" == *'ranked.warm_get'* ]]
  [[ "$output" == *'ranked.cold_get'* ]]

  # Multi-target timed run where one package has a malformed, zero-byte, or whitespace-only
  # bench-tags.json MUST fail closed BEFORE CSV publication with a non-zero jq exit diagnostic.
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_FILTER="ranked.warm_get" \
    run "$frost_bash" "$work/scripts/bench-native.sh" run
  [ "$status" -ne 0 ]
  [[ "$output" == *'failed to query bench-tags sidecar'* ]]
  [[ "$output" != *'jq exit 0'* ]]
  [[ "$output" =~ jq\ exit\ [1-9][0-9]* ]]
  [[ "$output" != *'ranked.warm_get,10,'* ]]

  : >"$work/crates/frost-bad/verification/metadata/bench-tags.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_FILTER="ranked.warm_get" \
    run "$frost_bash" "$work/scripts/bench-native.sh" run
  [ "$status" -ne 0 ]
  [[ "$output" == *'failed to query bench-tags sidecar'* ]]
  [[ "$output" != *'jq exit 0'* ]]
  [[ "$output" =~ jq\ exit\ [1-9][0-9]* ]]
  [[ "$output" != *'ranked.warm_get,10,'* ]]

  printf '   \n\t\n' >"$work/crates/frost-bad/verification/metadata/bench-tags.json"
  FROST_BENCH_LOCK_DIR="$lock_dir" CARGO="$work/cargo-stub" BENCH_FILTER="ranked.warm_get" \
    run "$frost_bash" "$work/scripts/bench-native.sh" run
  [ "$status" -ne 0 ]
  [[ "$output" == *'failed to query bench-tags sidecar'* ]]
  [[ "$output" != *'jq exit 0'* ]]
  [[ "$output" =~ jq\ exit\ [1-9][0-9]* ]]
  [[ "$output" != *'ranked.warm_get,10,'* ]]

  # Build-capable bench-list participates in the shared host lock (times out with exit 3 while lock is held).
  "$frost_bash" "$work/scripts/bench-lock.sh" --lock-dir "$lock_dir" -- "$frost_bash" -c 'sleep 3' &
  local holder=$!
  local w=0
  while [[ ! -f $lock_dir/owner && $w -lt 30 ]]; do
    sleep 0.1
    w=$((w + 1))
  done
  [ -f "$lock_dir/owner" ]
  FROST_BENCH_LOCK_DIR="$lock_dir" FROST_BENCH_LOCK_TIMEOUT=1 CARGO="$work/cargo-stub" \
    BENCH_PKG="frost-int" BENCH="ranked" \
    run "$frost_bash" "$work/scripts/bench-native.sh" list
  [ "$status" -eq 3 ]
  wait "$holder" || true
  [ ! -d "$lock_dir" ]
}

@test "shell-portability requires exact pinned make and bash versions" {
  local port_script="$BATS_TEST_DIRNAME/../../scripts/shell-portability.sh"
  local stubs="$BATS_TEST_TMPDIR/port-stubs"
  mkdir -p "$stubs"

  printf '#!/usr/bin/env bash\nprintf "GNU Make 4.4.1\\n"\n' >"$stubs/make-4.4.1"
  printf '#!/usr/bin/env bash\nprintf "GNU Make 4.4.10\\n"\n' >"$stubs/make-4.4.10"
  printf '#!/usr/bin/env bash\nprintf "GNU Make 3.81\\n"\n' >"$stubs/make-3.81"
  printf '#!/usr/bin/env bash\nprintf "GNU Make 3.810\\n"\n' >"$stubs/make-3.810"
  printf '#!/usr/bin/env bash\nprintf "GNU bash, version 5.3.20(1)-release (test)\\n"\n' >"$stubs/bash-5.3"
  printf '#!/usr/bin/env bash\nprintf "GNU bash, version 3.2.57(1)-release (test)\\n"\n' >"$stubs/bash-3.2.57"
  printf '#!/usr/bin/env bash\nprintf "GNU bash, version 3.2.48(1)-release (test)\\n"\n' >"$stubs/bash-3.2.48"
  chmod +x "$stubs"/*

  SHELL_PORTABILITY_MAKE_MODERN="$stubs/make-4.4.10" \
    SHELL_PORTABILITY_MAKE_LEGACY="$stubs/make-3.81" \
    SHELL_PORTABILITY_BASH_MODERN="$stubs/bash-5.3" \
    SHELL_PORTABILITY_BASH_LEGACY="$stubs/bash-3.2.57" \
    run "$frost_bash" "$port_script"
  [ "$status" -eq 2 ]
  [[ "$output" == *'must be exact GNU Make 4.4.1'* ]]

  SHELL_PORTABILITY_MAKE_MODERN="$stubs/make-4.4.1" \
    SHELL_PORTABILITY_MAKE_LEGACY="$stubs/make-3.810" \
    SHELL_PORTABILITY_BASH_MODERN="$stubs/bash-5.3" \
    SHELL_PORTABILITY_BASH_LEGACY="$stubs/bash-3.2.57" \
    run "$frost_bash" "$port_script"
  [ "$status" -eq 2 ]
  [[ "$output" == *'must be exact GNU Make 3.81'* ]]

  SHELL_PORTABILITY_MAKE_MODERN="$stubs/make-4.4.1" \
    SHELL_PORTABILITY_MAKE_LEGACY="$stubs/make-3.81" \
    SHELL_PORTABILITY_BASH_MODERN="$stubs/bash-5.3" \
    SHELL_PORTABILITY_BASH_LEGACY="$stubs/bash-3.2.48" \
    run "$frost_bash" "$port_script"
  [ "$status" -eq 2 ]
  [[ "$output" == *'must be exact GNU Bash 3.2.57'* ]]
}
