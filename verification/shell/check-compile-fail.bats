#!/usr/bin/env bats

setup() {
  # Always reset ownership state so caller-inherited variables are never deleted.
  frost_ccf_fixture=""
  frost_ccf_owned=0
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/check-compile-fail.sh"
  frost_ccf_fixture="$BATS_TEST_TMPDIR/ccf fixture"
  mkdir -p "$frost_ccf_fixture/src"
  frost_ccf_owned=1

  cat >"$frost_ccf_fixture/src/lib.rs" <<'RUST'
fn sample() {
    let _ok = 0u8;
    let _hit = trigger_err(); //^ TARGET(probe_hit)
    let _other = decoy_target(); //^ TARGET(probe_decoy)
    let _actual = decoy_actual(); //^ ACTUAL(probe_decoy)
    let _dup1 = dup_a(); //^ TARGET(dup_probe)
    let _dup2 = dup_b(); //^ TARGET(dup_probe)
}
RUST
}

teardown() {
  if ((frost_ccf_owned == 1)) \
    && [[ -n $frost_ccf_fixture && $frost_ccf_fixture == "$BATS_TEST_TMPDIR"/* && -d $frost_ccf_fixture ]]; then
    rm -rf -- "$frost_ccf_fixture"
  fi
}

run_capture() {
  stdout_file="$BATS_TEST_TMPDIR/ccf.stdout"
  stderr_file="$BATS_TEST_TMPDIR/ccf.stderr"
  : >"$stdout_file"
  : >"$stderr_file"
  if "$@" >"$stdout_file" 2>"$stderr_file"; then
    status=0
  else
    status=$?
  fi
  stdout_text=$(<"$stdout_file")
  stderr_text=$(<"$stderr_file")
}

build_stub_line_map() {
  local repo_root=$1 out_file=$2
  awk '
    function emit_file(target, fname,   ln, line, rest, tok, kind, probe, pre) {
      ln = 0
      while ((getline line < fname) > 0) {
        sub(/\r$/, "", line)
        ln++
        rest = line
        while (match(rest, /\/\/\^ (TARGET|ACTUAL)\([A-Za-z0-9_]+\)/)) {
          tok = substr(rest, RSTART, RLENGTH)
          pre = substr(line, 1, index(line, tok) - 1)
          kind = substr(tok, 5, 6)
          probe = substr(tok, 12, length(tok) - 12)
          gsub(/[ \t]/, "", pre)
          printf "%s:%s:%s\t%d\n", target, kind, probe, (pre == "" ? ln - 1 : ln)
          rest = substr(rest, RSTART + RLENGTH)
        }
      }
      close(fname)
    }
    BEGIN {
      emit_file("frost_domain_downstream", ARGV[1])
      emit_file("frost_int_downstream", ARGV[2])
      emit_file("frost_profile_downstream", ARGV[3])
      emit_file("frost_exotic_downstream", ARGV[4])
      exit 0
    }
  ' \
    "$repo_root/crates/frost-collections/verification/domain-downstream/src/lib.rs" \
    "$repo_root/crates/frost-collections/verification/int-key-downstream/src/lib.rs" \
    "$repo_root/crates/frost-collections/verification/profile-downstream/src/lib.rs" \
    "$repo_root/crates/frost-collections/verification/exotic-downstream/src/lib.rs" \
    >"$out_file"
}

assert_no_compile_fail_tmpdirs() {
  local tmp_dir=$1 remaining
  remaining=$(find "$tmp_dir" -maxdepth 1 -name 'frost-compile-fail.*' -print)
  [ -z "$remaining" ]
}

write_stub_cargo() {
  local stub_path=$1
  cat >"$stub_path" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
subcmd=$1
shift
manifest=''
cfg_val=''
dep_out=''
feat_val=''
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
  *domain-downstream/Cargo.toml) target="frost_domain_downstream" ;;
  *int-key-downstream/Cargo.toml) target="frost_int_downstream" ;;
  *profile-downstream/Cargo.toml) target="frost_profile_downstream" ;;
  *exotic-downstream/Cargo.toml) target="frost_exotic_downstream" ;;
  *)
    printf 'unexpected manifest %s\n' "$manifest" >&2
    exit 98
    ;;
esac
source_file="${manifest%/Cargo.toml}/src/lib.rs"
[[ -f $source_file ]] || exit 96

if [[ $subcmd == tree ]]; then
  printf 'frost-profile-downstream v0.0.0\n'
  printf 'frost-collections v0.4.0\n'
  printf 'frost-core v0.4.0\n'
  printf 'frost-domain v0.4.0\n'
  case "${target}:${feat_val:-default}" in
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
  exit 0
fi

if [[ $subcmd == check ]]; then
  if [[ ${FROST_COMPILE_FAIL_EXPECTED_PROBES+x} != x || -n $FROST_COMPILE_FAIL_EXPECTED_PROBES ]]; then
    printf 'expected empty FROST_COMPILE_FAIL_EXPECTED_PROBES on anti-vacuity check\n' >&2
    exit 99
  fi
  printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":{"code":"unexpected_cfgs"},"message":"unexpected `cfg` condition value","spans":[],"children":[]}}\n' "$target"
  exit 101
fi

if [[ -z ${FROST_COMPILE_FAIL_EXPECTED_PROBES:-} ]]; then
  printf 'expected non-empty FROST_COMPILE_FAIL_EXPECTED_PROBES on %s\n' "$subcmd" >&2
  exit 99
fi

if [[ $subcmd == test ]]; then
  exit 0
fi

if [[ $subcmd == rustc ]]; then
  if [[ -n $dep_out ]]; then
    if [[ -n ${TMPDIR:-} && $dep_out != "$TMPDIR"/frost-compile-fail.*/* ]]; then
      printf 'expected dep-info path inside TMPDIR (%s), got %s\n' "$TMPDIR" "$dep_out" >&2
      exit 95
    fi
    if [[ ${STUB_SIGNAL_TERM_ON_DEP_INFO:-0} -eq 1 ]]; then
      kill -TERM "$PPID"
      exit 143
    fi
    if [[ ${STUB_DEP_INFO_FAIL:-0} -eq 1 ]]; then
      printf 'simulated dep-info failure\n' >&2
      exit 42
    fi
    printf '%s: src/lib.rs\n' "$dep_out" >"$dep_out"
    exit 0
  fi

  probe=${cfg_val#frost_compile_fail_probe=\"}
  probe=${probe%\"}
  if [[ $'\n'"$FROST_COMPILE_FAIL_EXPECTED_PROBES"$'\n' != *$'\n'"$probe"$'\n'* ]]; then
    printf 'probe %s missing from FROST_COMPILE_FAIL_EXPECTED_PROBES\n' "$probe" >&2
    exit 99
  fi

  if [[ -n ${STUB_STOP_ON_PROBE:-} && $probe == "$STUB_STOP_ON_PROBE" ]]; then
    printf 'sentinel: stopped on %s\n' "$probe" >&2
    exit 0
  fi

  if ((is_test_profile == 1)); then
    case "${STUB_TEST_PROFILE_MODE:-artifact_true}" in
      empty)
        printf 'simulated empty test-profile stderr\n' >&2
        exit 101
        ;;
      malformed)
        printf '{malformed-test-profile-json\n'
        exit 101
        ;;
      artifact_false)
        printf '{"reason":"compiler-artifact","target":{"name":"%s"},"profile":{"test":false}}\n' "$target"
        exit 0
        ;;
      artifact_true)
        printf '{"reason":"compiler-artifact","target":{"name":"%s"},"profile":{"test":true}}\n' "$target"
        exit 0
        ;;
      *)
        printf 'unknown STUB_TEST_PROFILE_MODE: %s\n' "${STUB_TEST_PROFILE_MODE:-}" >&2
        exit 94
        ;;
    esac
  fi

  marker_kind=TARGET
  if [[ $probe == decoy_* ]]; then
    marker_kind=ACTUAL
  fi
  lookup_key="${target}:${marker_kind}:${probe}"
  found=0
  while IFS=$'\t' read -r map_key map_line; do
    if [[ $map_key == "$lookup_key" ]]; then
      found=$map_line
      break
    fi
  done <"$STUB_LINE_MAP"

  case "${target}:${probe}" in
    frost_domain_downstream:e0433_private_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `__private` in `domain`'
      ;;
    frost_domain_downstream:e0433_traits_private_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `__private` in `traits`'
      ;;
    frost_domain_downstream:e0433_sealed_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `sealed` in `domain`'
      ;;
    frost_domain_downstream:e0603_traits_sealed_path)
      code_json='{"code":"E0603"}'
      msg='module `sealed` is private'
      ;;
    frost_domain_downstream:e0433_region_private_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `__private` in `region`'
      ;;
    frost_domain_downstream:e0433_region_sealed_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `sealed` in `region`'
      ;;
    frost_domain_downstream:e0277_local_continuum_extensional | frost_domain_downstream:e0277_continuum_is_subset | frost_domain_downstream:e0277_std_system_time_is_subset | frost_domain_downstream:decoy_wrong_span_e0277)
      code_json='{"code":"E0277"}'
      msg='the trait bound `ExtensionalDomain` is not satisfied'
      ;;
    frost_domain_downstream:e0119_manual_extensional)
      code_json='{"code":"E0119"}'
      msg='conflicting implementations of trait `ExtensionalDomain`'
      ;;
    frost_domain_downstream:e0369_continuum_eq)
      code_json='{"code":"E0369"}'
      msg='binary operation `==` cannot be applied to type `Interval<LocalContinuum>`'
      ;;
    frost_domain_downstream:e0369_std_instant_eq)
      code_json='{"code":"E0369"}'
      msg='binary operation `==` cannot be applied to type `Interval<Instant>`'
      ;;
    frost_domain_downstream:e0277_lower_end_evil)
      code_json='{"code":"E0277"}'
      msg='the trait bound `LowerEnd` is not satisfied'
      ;;
    frost_domain_downstream:e0277_upper_end_evil)
      code_json='{"code":"E0277"}'
      msg='the trait bound `UpperEnd` is not satisfied'
      ;;
    frost_domain_downstream:e0277_density_for_evil)
      code_json='{"code":"E0277"}'
      msg='the trait bound `DensityFor` is not satisfied'
      ;;
    frost_domain_downstream:e0271_dense_discrete)
      code_json='{"code":"E0271"}'
      msg='type mismatch resolving `Discrete`'
      ;;
    frost_domain_downstream:e0277_dense_covered)
      code_json='{"code":"E0277"}'
      msg='the trait bound `CoveredDomain` is not satisfied'
      ;;
    frost_domain_downstream:e0277_snowflake_interval_key | frost_int_downstream:e0277_snowflake_interval_key | frost_int_downstream:e0277_big_rational_interval_key)
      code_json='{"code":"E0277"}'
      msg='the trait bound `IntervalKey` is not satisfied'
      ;;
    frost_domain_downstream:e0277_big_rational_word_codec | frost_domain_downstream:e0277_lex_order_only_word_codec)
      code_json='{"code":"E0277"}'
      msg='the trait bound `WordCodec` is not satisfied'
      ;;
    frost_domain_downstream:e0277_lex_dense_ordered)
      code_json='{"code":"E0277"}'
      msg='the trait bound `OrderedDomain` is not satisfied'
      ;;
    frost_domain_downstream:e0277_lex_unit_u128_bounded | frost_domain_downstream:e0277_lex_u128_unit_bounded | frost_domain_downstream:e0277_lex_u64_u64_bounded)
      code_json='{"code":"E0277"}'
      msg='the trait bound `BoundedCardinality` is not satisfied'
      ;;
    frost_domain_downstream:e0277_lex_nz128_nz128_ranked | frost_domain_downstream:e0277_lex_u128_u128_ranked)
      code_json='{"code":"E0277"}'
      msg='the trait bound `Ranked` is not satisfied'
      ;;
    frost_domain_downstream:e0271_mychar_cover_preserving)
      code_json='{"code":"E0271"}'
      msg='type mismatch resolving `CoverSpec`'
      ;;
    frost_domain_downstream:e0271_myu128_bounded_cardinality | frost_domain_downstream:e0271_full_u128_count)
      code_json='{"code":"E0271"}'
      msg='type mismatch resolving `BoundedSpec`'
      ;;
    frost_domain_downstream:e0046_incomplete_domain_query)
      code_json='{"code":"E0046"}'
      msg='not all trait items implemented, missing: `is_cover_query`'
      ;;
    frost_domain_downstream:e0080_bounded_domain_inverted_range)
      code_json='{"code":"E0080"}'
      msg='bounded_domain! lower bound must be <= upper bound'
      ;;
    frost_domain_downstream:bounded_domain_bad_syntax)
      code_json='null'
      msg='invalid `bounded_domain!` syntax'
      ;;
    frost_int_downstream:e0308_distinct_domains)
      code_json='{"code":"E0308"}'
      msg='mismatched types: expected `OrderId`'
      ;;
    frost_int_downstream:e0119_manual_int_key)
      code_json='{"code":"E0119"}'
      msg='conflicting implementations of trait `IntKey`'
      ;;
    frost_int_downstream:e0277_big_rational_int_key)
      code_json='{"code":"E0277"}'
      msg='the trait bound `IntKey` is not satisfied'
      ;;
    frost_int_downstream:e0277_tick_u128_int_key)
      code_json='{"code":"E0277"}'
      msg='the trait bound `IntWord` is not satisfied'
      ;;
    frost_int_downstream:e0433_backend_roaring_without_feature)
      code_json='{"code":"E0433"}'
      msg='cannot find `roaring` in `backend`'
      ;;
    frost_int_downstream:e0432_roaring_adapter_without_feature)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::adapters::RoaringBitmapAdapter`'
      ;;
    frost_profile_downstream:e0277_encoded_*_not_send)
      code_json='{"code":"E0277"}'
      msg='cannot be sent between threads safely'
      ;;

    frost_profile_downstream:e0277_mutable_*_encoded)
      code_json='{"code":"E0277"}'
      msg='may be frozen-only: build through a fallible freeze plan'
      ;;
    frost_profile_downstream:e0119_forge_*)
      code_json='{"code":"E0119"}'
      msg='conflicting implementations of trait `SetProfile<LocalKey>`'
      ;;
    frost_profile_downstream:e0277_forge_encoded_set_profile | frost_profile_downstream:e0277_forge_local_marker_set_profile | frost_profile_downstream:e0277_forge_intervals_set_profile)
      code_json='{"code":"E0277"}'
      msg='sealed::SetProfile is not implemented'
      ;;
    frost_profile_downstream:e0277_forge_encoded_mutable_set_profile)
      code_json='{"code":"E0277"}'
      msg='sealed::MutableSetProfile is not implemented'
      ;;
    frost_profile_downstream:e0433_*_private | frost_profile_downstream:e0433_*_sealed)
      # `e0433_<module>_<segment>`; the root probes name the facade crate.
      code_json='{"code":"E0433"}'
      module=${probe#e0433_}
      module=${module%_*}
      segment=${probe##*_}
      if [[ $module == root ]]; then
        module=frost
      fi
      if [[ $segment == private ]]; then
        segment=__private
      fi
      msg="cannot find \`${segment}\` in \`${module}\`"
      ;;
    frost_profile_downstream:e0433_buf_facade_path)
      code_json='{"code":"E0433"}'
      msg='cannot find `buf` in `frost`'
      ;;
    frost_profile_downstream:e0433_*_crate_unlinked)
      code_json='{"code":"E0433"}'
      crate=${probe#e0433_}
      crate=${crate%_crate_unlinked}
      msg="cannot find module or crate \`frost_${crate}\` in this scope"
      ;;
    frost_profile_downstream:e0603_adapters_serde_sealed | frost_profile_downstream:e0603_interval_*_sealed)
      code_json='{"code":"E0603"}'
      msg='module `sealed` is private'
      ;;
    frost_profile_downstream:e0432_interval_kernel)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::interval::kernel`'
      ;;
    frost_profile_downstream:e0432_interval_tree)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::interval::tree`'
      ;;
    frost_profile_downstream:e0277_mutable_interval_tree_snapshot)
      code_json='{"code":"E0277"}'
      msg='the trait bound `IntervalTree<u32, u8>: SnapshotValue` is not satisfied'
      ;;
    frost_profile_downstream:e0277_snapshot_store_frozen_dashmap)
      code_json='{"code":"E0277"}'
      msg='`DashMap<u32, u8>` is not an audited `Eligible` backend for `Frozen<B>`'
      ;;
    frost_profile_downstream:e0277_snapshot_store_*)
      code_json='{"code":"E0277"}'
      msg='`F` cannot be published in `SnapshotStore`'
      ;;
    frost_profile_downstream:e0277_forge_snapshot_value | frost_profile_downstream:e0277_forge_concurrent_snapshot_value)
      code_json='{"code":"E0277"}'
      msg='the trait bound `LocalSnapshot: frost_core::__private::sealed::SnapshotValue` is not satisfied'
      ;;
    frost_profile_downstream:e0277_forge_snapshot_bimap_side)
      code_json='{"code":"E0277"}'
      msg='the trait bound `LocalSnapshot: frost_core::__private::sealed::SnapshotBimapSide` is not satisfied'
      ;;
    frost_profile_downstream:e0277_forge_eligible)
      code_json='{"code":"E0277"}'
      msg='the trait bound `LocalSnapshot: frost_core::__private::sealed::Eligible` is not satisfied'
      ;;
    frost_profile_downstream:e0603_bimap_side_build)
      code_json='{"code":"E0603"}'
      msg='trait import `BimapSideBuild` is private'
      ;;
    frost_profile_downstream:e0603_borrowed_bimap_side)
      code_json='{"code":"E0603"}'
      msg='trait import `BorrowedBimapSide` is private'
      ;;
    frost_profile_downstream:e0277_hashed_frozen_list)
      code_json='{"code":"E0277"}'
      msg='sequence profiles are `Stored` and `Inline<N>`'
      ;;
    frost_profile_downstream:e0277_intervals_bag)
      code_json='{"code":"E0277"}'
      msg='interval profiles do not provide bags'
      ;;
    frost_profile_downstream:e0277_intervals_multimap | frost_profile_downstream:e0277_intervals_set_multimap)
      code_json='{"code":"E0277"}'
      msg='use `FrozenIntervalTree<V, T>` for overlapping interval keys'
      ;;
    frost_profile_downstream:e0277_intervals_bimap)
      code_json='{"code":"E0277"}'
      msg='interval profiles do not provide bimap sides'
      ;;
    frost_profile_downstream:e0117_orphan_foreign_profile)
      code_json='{"code":"E0117"}'
      msg='only traits defined in the current crate can be implemented'
      ;;
    frost_profile_downstream:e0210_orphan_uncovered_param)
      code_json='{"code":"E0210"}'
      msg='type parameter `P` must be covered by another type'
      ;;
    frost_profile_downstream:e0432_hashed_alloc_only)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::profile::Hashed`'
      ;;
    frost_profile_downstream:e0432_stored_alias_without_alloc)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::profile::FrozenSet`'
      ;;
    frost_exotic_downstream:e0277_mutable_*)
      code_json='{"code":"E0277"}'
      msg='may be frozen-only: build through a fallible freeze plan'
      ;;
    frost_exotic_downstream:e0277_lpm_*_set_contains_ipv*_addr | frost_exotic_downstream:e0277_lpm_*_value_ref_ipv*_addr)
      # `e0277_lpm_<table>_<trait>_ipv<family>_addr`
      code_json='{"code":"E0277"}'
      family=${probe%_addr}
      family=${family##*_ipv}
      read_trait=SetContains
      if [[ $probe == *_value_ref_* ]]; then
        read_trait=ValueRef
      fi
      msg="the trait bound \`FrozenLpmTable: ${read_trait}<Ipv${family}Addr>\` is not satisfied"
      ;;
    frost_exotic_downstream:e0277_lpm_*_set_profile_marker)
      code_json='{"code":"E0277"}'
      msg='`FrozenLpmTable` is not a set profile for keys of type `Ipv4Net`'
      ;;
    frost_exotic_downstream:e0277_lpm_*_map_profile_marker)
      code_json='{"code":"E0277"}'
      msg='`FrozenLpmTable` is not a map profile for keys of type `Ipv4Net`'
      ;;
    frost_exotic_downstream:e0277_filter_* | frost_exotic_downstream:e0277_static_func_*)
      code_json='{"code":"E0277"}'
      case "$probe" in
        *_set_contains) needle='SetContains<u64>' ;;
        *_batch_contains) needle='BatchContains<u64>' ;;
        *_set_get) needle='SetGet<u64>' ;;
        *_value_ref) needle='ValueRef<u64>' ;;
        *_frozen_set_engine) needle='FrozenSetEngine' ;;
        *_frozen_map_engine) needle='FrozenMapEngine' ;;
        *_lookup_ref) needle='LookupRef<u64>' ;;
        *_entries) needle='Entries' ;;
      esac
      msg="required capability ${needle}"
      ;;
    frost_exotic_downstream:e0277_prefiltered_*)
      code_json='{"code":"E0277"}'
      case "$probe" in
        e0277_prefiltered_mutable_set_parts) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_mutable_map_parts) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_mutable_set_build) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_mutable_map_build) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_shared_set_parts) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_mutable_set_read) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_mutable_map_read) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_shared_set_read) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_deref_mut) needle='DerefMut' ;;
        e0277_prefiltered_set_insert) needle='SetInsert' ;;
        e0277_prefiltered_set_remove) needle='SetRemove<u64>' ;;
        e0277_prefiltered_map_insert) needle='MapInsert' ;;
        e0277_prefiltered_map_remove) needle='MapRemove<u64>' ;;
        e0277_prefiltered_snapshot_mutable_inner) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_snapshot_mutable_filter) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_snapshot_shared_inner) needle='cannot be published in `SnapshotStore`' ;;
        e0277_prefiltered_snapshot_nested_mutable_inner) needle='cannot be published in `SnapshotStore`' ;;
      esac
      msg="$needle"
      ;;
    frost_exotic_downstream:e0596_prefiltered_inner_mut)
      code_json='{"code":"E0596"}'
      msg='cannot borrow data in a `&` reference as mutable'
      ;;
    frost_exotic_downstream:e0277_snapshot_store_*)
      code_json='{"code":"E0277"}'
      msg='`F` cannot be published in `SnapshotStore`'
      ;;
    frost_exotic_downstream:e0277_forge_snapshot_value)
      code_json='{"code":"E0277"}'
      msg='the trait bound `LocalPrefixWrapper: frost_core::__private::sealed::SnapshotValue` is not satisfied'
      ;;
    frost_exotic_downstream:e0433_*_private | frost_exotic_downstream:e0433_*_sealed)
      code_json='{"code":"E0433"}'
      module=${probe#e0433_}
      module=${module%_*}
      segment=${probe##*_}
      if [[ $module == root ]]; then
        module=frost
      fi
      if [[ $segment == private ]]; then
        segment=__private
      fi
      msg="cannot find \`${segment}\` in \`${module}\`"
      ;;
    frost_exotic_downstream:e0433_*_crate_unlinked)
      code_json='{"code":"E0433"}'
      crate=${probe#e0433_}
      crate=${crate%_crate_unlinked}
      msg="cannot find module or crate \`frost_${crate}\` in this scope"
      ;;
    frost_exotic_downstream:e0432_mphf_plan)
      code_json='{"code":"E0432"}'
      msg='unresolved import `frost::mphf::MphfPlan`'
      ;;
    *)
      printf 'unrecognized probe %s:%s\n' "$target" "$probe" >&2
      exit 97
      ;;
  esac

  printf '{"reason":"compiler-message","target":{"name":"%s"},"message":{"level":"error","code":%s,"message":"%s","spans":[{"file_name":"src/lib.rs","line_start":%s,"line_end":%s,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    "$target" "$code_json" "$msg" "$found" "$found"
  exit 101
fi
STUB
  chmod +x "$stub_path"
}

@test "CLI subcommands reject invalid arity and unknown flags with exit 2 and usage on stderr" {
  run_capture "$frost_bash" "$frost_script" --grade-json a b c d e f
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--grade-json'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json a b c d e f g h extra
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--grade-json'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json a b c d e f
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--grade-decoy-json'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json a b c d e f g extra
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--grade-decoy-json'* ]]

  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json only_target
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--check-unexpected-cfgs-json'* ]]

  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json target file extra
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--check-unexpected-cfgs-json'* ]]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory only_dir
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--check-source-inventory'* ]]

  run_capture "$frost_bash" "$frost_script" --validate-probe-name
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--validate-probe-name'* ]]

  run_capture "$frost_bash" "$frost_script" --validate-probe-name one two
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'--validate-probe-name'* ]]

  run_capture "$frost_bash" "$frost_script" --unknown-flag
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'[project-root]'* ]]

  run_capture "$frost_bash" "$frost_script" -h
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'[project-root]'* ]]

  run_capture "$frost_bash" "$frost_script" "$frost_ccf_fixture" extra_root
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'Usage:'*'[project-root]'* ]]
}

@test "default mode fails closed when project-root does not exist" {
  run_capture "$frost_bash" "$frost_script" "$frost_ccf_fixture/missing-root"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [ -n "$stderr_text" ]
}

@test "grade subcommands reject missing files and invalid probe names with exit 2" {
  printf '{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    >"$frost_ccf_fixture/valid.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/missing.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/valid.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read source file'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/missing.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read compiler JSON file'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    bad-probe E0277 "ExtensionalDomain" "$frost_ccf_fixture/valid.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'invalid compile-fail probe name'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-decoy-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    "bad probe" E0277 "ExtensionalDomain" "$frost_ccf_fixture/valid.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'invalid compile-fail probe name'* ]]

  run_capture "$frost_bash" "$frost_script" --check-unexpected-cfgs-json \
    "frost_domain_downstream" "$frost_ccf_fixture/missing.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read compiler JSON file'* ]]
}

@test "marker parser rejects missing, duplicate, and line-1 standalone caret markers with exit 2" {
  printf '{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    >"$frost_ccf_fixture/diag.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    absent_probe E0277 "ExtensionalDomain" "$frost_ccf_fixture/diag.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'missing marker //^ TARGET(absent_probe)'* ]]

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    dup_probe E0277 "ExtensionalDomain" "$frost_ccf_fixture/diag.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'duplicate marker //^ TARGET(dup_probe)'* ]]

  cat >"$frost_ccf_fixture/src/line1.rs" <<'RUST'
  //^ TARGET(line_one_caret)
fn after() {}
RUST

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/line1.rs" "frost_domain_downstream" "src/line1.rs" \
    line_one_caret E0277 "ExtensionalDomain" "$frost_ccf_fixture/diag.json"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'on line 1 has no preceding line'* ]]
}

@test "marker parser resolves inline and standalone caret markers across CRLF line endings" {
  printf 'fn crlf_demo() {\r\n    let _a = err_inline(); //^ TARGET(crlf_inline)\r\n    err_caret();\r\n    //^ TARGET(crlf_caret)\r\n}\r\n' \
    >"$frost_ccf_fixture/src/crlf.rs"

  printf '{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"src/crlf.rs","line_start":2,"line_end":2,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    >"$frost_ccf_fixture/crlf_line2.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/crlf.rs" "frost_domain_downstream" "src/crlf.rs" \
    crlf_inline E0277 "ExtensionalDomain" "$frost_ccf_fixture/crlf_line2.json"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]

  printf '{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0046"},"message":"is_cover_query","spans":[{"file_name":"src/crlf.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    >"$frost_ccf_fixture/crlf_line3.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/crlf.rs" "frost_domain_downstream" "src/crlf.rs" \
    crlf_caret E0046 "is_cover_query" "$frost_ccf_fixture/crlf_line3.json"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]

  # Off-by-one line 4 (the caret comment line itself) must not match crlf_caret.
  printf '{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0046"},"message":"is_cover_query","spans":[{"file_name":"src/crlf.rs","line_start":4,"line_end":4,"is_primary":true,"label":null,"expansion":null}],"children":[]}}\n' \
    >"$frost_ccf_fixture/crlf_line4.json"

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/crlf.rs" "frost_domain_downstream" "src/crlf.rs" \
    crlf_caret E0046 "is_cover_query" "$frost_ccf_fixture/crlf_line4.json"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'probe crlf_caret failed grading'* ]]
}

@test "JSON grader normalizes Windows backslashes, matches multiline spans, and matches label or child text" {
  cat >"$frost_ccf_fixture/win_multiline_label.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"generic trait error","spans":[{"file_name":"src\\lib.rs","line_start":2,"line_end":4,"is_primary":true,"label":"requires ExtensionalDomain bound","expansion":null}],"children":[]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/win_multiline_label.json"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]

  cat >"$frost_ccf_fixture/child_text.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"generic trait error","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":"here","expansion":null}],"children":[{"level":"note","code":null,"message":"required by a bound in `ExtensionalDomain`","spans":[],"children":[]}]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/child_text.json"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]
}

@test "JSON grader walks nested macro expansion chains to outermost callsite and rejects inner-only matches" {
  cat >"$frost_ccf_fixture/nested_ok.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"/inner_macro.rs","line_start":80,"line_end":80,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"/outer_macro.rs","line_start":40,"line_end":40,"is_primary":false,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":false,"label":null,"expansion":null}}}}}],"children":[]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/nested_ok.json"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]

  cat >"$frost_ccf_fixture/nested_wrong_outer.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"/inner_macro.rs","line_start":80,"line_end":80,"is_primary":true,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":false,"label":null,"expansion":{"span":{"file_name":"src/lib.rs","line_start":4,"line_end":4,"is_primary":false,"label":null,"expansion":null}}}}}],"children":[]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/nested_wrong_outer.json"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'probe probe_hit failed grading'* ]]
}

@test "JSON grader vetoes nested child unexpected_cfgs and returns exit 1 on warning-only or empty streams" {
  cat >"$frost_ccf_fixture/child_ucfg.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"error","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"note","code":null,"message":"wrapper","spans":[],"children":[{"level":"warning","code":{"code":"unexpected_cfgs"},"message":"nested unexpected cfg","spans":[],"children":[]}]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/child_ucfg.json"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'probe probe_hit failed grading'* ]]

  cat >"$frost_ccf_fixture/warn_only.json" <<'JSON'
{"reason":"compiler-message","target":{"name":"frost_domain_downstream"},"message":{"level":"warning","code":{"code":"E0277"},"message":"ExtensionalDomain","spans":[{"file_name":"src/lib.rs","line_start":3,"line_end":3,"is_primary":true,"label":null,"expansion":null}],"children":[]}}
JSON

  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/warn_only.json"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'probe probe_hit failed grading'* ]]

  : >"$frost_ccf_fixture/empty.json"
  run_capture "$frost_bash" "$frost_script" --grade-json \
    "$frost_ccf_fixture/src/lib.rs" "frost_domain_downstream" "src/lib.rs" \
    probe_hit E0277 "ExtensionalDomain" "$frost_ccf_fixture/empty.json"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'probe probe_hit failed grading'* ]]
}

@test "dep-info inventory handles escaped hashes, doubled dollars, symlinked modules, and missing paths" {
  local inv_dir="$frost_ccf_fixture/dep_cases"
  mkdir -p "$inv_dir/src" "$inv_dir/external"
  : >"$inv_dir/src/lib.rs"
  : >"$inv_dir/src/hash#name.rs"
  : >"$inv_dir/src/cost\$item.rs"
  : >"$inv_dir/external/real_target.rs"
  ln -s "$inv_dir/external/real_target.rs" "$inv_dir/src/linked_mod.rs"

  cat >"$inv_dir/escaped.d" <<'DEP'
target/libdemo.rlib: src/lib.rs src/hash\#name.rs src/cost$$item.rs src/linked_mod.rs
DEP

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_dir/src" "$inv_dir/escaped.d"
  [ "$status" -eq 0 ]
  [ -z "$stdout_text" ]
  [ -z "$stderr_text" ]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_dir/no-such-src" "$inv_dir/escaped.d"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read source directory'* ]]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_dir/src/lib.rs" "$inv_dir/escaped.d"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read source directory'* ]]

  run_capture "$frost_bash" "$frost_script" --check-source-inventory \
    "$inv_dir/src" "$inv_dir/missing.d"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'cannot read dep-info file'* ]]
}

@test "strict cargo stub verifies test-profile artifact, empty, non-test, malformed JSON, and TMPDIR cleanup (L1, L2, L5)" {
  local stub_cargo="$frost_ccf_fixture/stub cargo"
  local line_map="$frost_ccf_fixture/line_map.tsv"
  local tmp_dir="$BATS_TEST_TMPDIR/tmp"
  local repo_root="$BATS_TEST_DIRNAME/../.."
  mkdir -p "$tmp_dir"
  build_stub_line_map "$repo_root" "$line_map"
  write_stub_cargo "$stub_cargo"

  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" STUB_TEST_PROFILE_MODE=empty \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'test-profile check produced no JSON output'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"

  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" STUB_TEST_PROFILE_MODE=artifact_false \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'did not contain compiler diagnostics or test artifact for target'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"

  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" STUB_TEST_PROFILE_MODE=malformed \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 2 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'jq unexpected_cfgs check failed'* ]]
  [[ "$stderr_text" == *'test-profile unexpected_cfgs check failed (grader error 2)'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"

  # Verify profile.test=true compiler-artifact acceptance on probe 1 under strict
  # FROST_COMPILE_FAIL_EXPECTED_PROBES + targeted per-probe needle grading without
  # repeating the full 60/34 baseline already covered by compile-fail-check.bats.
  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" \
    STUB_TEST_PROFILE_MODE=artifact_true STUB_STOP_ON_PROBE=e0433_traits_private_path \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'negative probe e0433_traits_private_path'*'unexpectedly compiled'* ]]
  [[ "$stderr_text" == *'sentinel: stopped on e0433_traits_private_path'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"
}

@test "strict cargo stub grades the complete production schedule with one probe-specific diagnostic for each probe" {
  local stub_cargo="$frost_ccf_fixture/stub full schedule"
  local line_map="$frost_ccf_fixture/line_map.tsv"
  local tmp_dir="$BATS_TEST_TMPDIR/tmp"
  local repo_root="$BATS_TEST_DIRNAME/../.."
  mkdir -p "$tmp_dir"
  build_stub_line_map "$repo_root" "$line_map"
  write_stub_cargo "$stub_cargo"

  # The stub table has one diagnostic text for each scheduled probe, and the
  # privacy texts name one module each. A probe without a table entry stops the
  # stub with exit 97, and a needle that its own text does not hold fails
  # grading, so this run keeps the table and the schedule synchronized.
  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 0 ]
  [ -z "$stderr_text" ]
  [ "$stdout_text" = 'Verified 342 structured compile-fail probe runs across 238 probes (22 positive sibling test runs + 1 fail-closed wrong-span decoy rejected + 4 unexpected_cfgs anti-vacuity gates + 4 dep-info source-inventory checks + 9 isolated dep-graph checks).' ]
  assert_no_compile_fail_tmpdirs "$tmp_dir"
}

@test "strict cargo stub propagates dep-info failure, classifies missing cargo, and cleans TMPDIR on TERM (L2, L3)" {
  local stub_cargo="$frost_ccf_fixture/stub dep fail"
  local line_map="$frost_ccf_fixture/line_map.tsv"
  local tmp_dir="$BATS_TEST_TMPDIR/tmp"
  local repo_root="$BATS_TEST_DIRNAME/../.."
  mkdir -p "$tmp_dir"
  build_stub_line_map "$repo_root" "$line_map"
  write_stub_cargo "$stub_cargo"

  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" STUB_DEP_INFO_FAIL=1 \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 42 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'failed to emit dep-info'* ]]
  [[ "$stderr_text" == *'simulated dep-info failure'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"

  run_capture env TMPDIR="$tmp_dir" CARGO="$frost_ccf_fixture/nonexistent-cargo" \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 1 ]
  [ -z "$stdout_text" ]
  [[ "$stderr_text" == *'did not emit an error-level unexpected_cfgs'* ]]
  [[ "$stderr_text" == *'nonexistent-cargo'* ]]
  assert_no_compile_fail_tmpdirs "$tmp_dir"

  run_capture env TMPDIR="$tmp_dir" CARGO="$stub_cargo" STUB_LINE_MAP="$line_map" STUB_SIGNAL_TERM_ON_DEP_INFO=1 \
    "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 143 ]
  [ -z "$stdout_text" ]
  assert_no_compile_fail_tmpdirs "$tmp_dir"
}

@test "safe setup and teardown preserve caller-inherited fixture paths and honor FROST_TEST_BATS (L4)" {
  local caller_dir="$BATS_TEST_TMPDIR/caller-owned"
  local bats_bin=${FROST_TEST_BATS:-bats}
  mkdir -p "$caller_dir"
  printf 'keep\n' >"$caller_dir/marker"

  run env frost_ccf_fixture="$caller_dir" frost_ccf_owned=1 \
    "$bats_bin" --filter 'default mode fails closed when project-root does not exist' "$BATS_TEST_FILENAME"
  [ "$status" -eq 0 ]
  [ -f "$caller_dir/marker" ]
}
