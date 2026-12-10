#!/usr/bin/env bash
# Shared benchmark case selector and cold-cache LLC admission helper.
# Matches Rust `ColdCacheGate` / `BenchTagFilter` / `raw.trim().parse::<usize>()`
# across bench-native.sh, bench-profile.sh, and bench-baab.sh.
# Compatible with Bash 3.2+ and 5.x (no mapfile or associative arrays).
set -euo pipefail
export LC_ALL=C

jq_bin=${JQ:-jq}

usage() {
  cat >&2 <<'EOF'
usage:
  bench-selector.sh llc-admitted [--llc-bytes VAL]
  bench-selector.sh select-sidecar --target REL_SRC [--pkg-dir DIR] [--tags-sidecar PATH] [--inv-sidecar PATH] [--filter NEEDLE] [--tags EXPR] [--scaling 0|1] [--llc-bytes VAL] [--allow-missing-sidecar]
  bench-selector.sh select-listing --file PATH [--filter NEEDLE] [--tags EXPR] [--scaling 0|1] [--llc-bytes VAL]
EOF
  exit 2
}

# Common jq definitions matching Rust `str::trim().parse::<usize>() >= 65_536`,
# `BenchTagFilter`, `scaling_mode()`, and `ColdCacheGate::from_env`.
# shellcheck disable=SC2016 # jq variables are intentional.
readonly JQ_COMMON_DEFS='
  def trim_rust_ws:
    sub("^[\t\n\u000b\u000c\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+"; "")
    | sub("[\t\n\u000b\u000c\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+$"; "");
  def strip_leading_zeros:
    if test("^0+$") then "0" else sub("^0+"; "") end;
  def llc_admitted($raw):
    ($raw | trim_rust_ws) as $s |
    if ($s | test("^\\+?[0-9]+$")) then
      ($s | ltrimstr("+") | strip_leading_zeros) as $d |
      (($d | length) < 20 or (($d | length) == 20 and $d <= "18446744073709551615"))
      and (($d | length) > 5 or (($d | length) == 5 and $d >= "65536"))
    else
      false
    end;
  def norm_val($k; $v):
    if $k == "size" and $v != "none" then ($v | ltrimstr("n") | strip_leading_zeros)
    elif $k == "hit_rate" and $v != "none" then ($v | ltrimstr("hit_") | strip_leading_zeros)
    else $v end;
  def parse_clauses($expr):
    if $expr == "" then [] else
      ($expr | split(";") | map(
        (startswith("no:")) as $pn |
        (if $pn then ltrimstr("no:") else . end) as $body |
        ($body | split("=")) as $kv |
        ($kv[0]) as $k |
        ($kv[1] | startswith("no:")) as $rn |
        (if $rn then ($kv[1] | ltrimstr("no:")) else $kv[1] end) as $rhs |
        {key: $k, neg: ($pn or $rn), vals: ($rhs | split("+") | map(norm_val($k; .)))}
      ))
    end;
  def selects_scaling($clauses; $needle; $scaling_flag):
    ($scaling_flag == "1")
    or ($needle != "" and ($needle | contains("scaling")))
    or (any($clauses[]; (.neg | not) and (
        (.key == "tier" and (.vals | index("scaling") != null))
        or (.key == "tag" and any(.vals[]; . == "scaling" or . == "non_pow2" or . == "string_key"))
        or (.key == "size" and any(.vals[]; . == "256" or . == "1000" or . == "4095" or . == "4097" or . == "10000" or . == "50000"))
        or (.key == "family" and any(.vals[]; endswith("_str")))
      )));
  def selects_cold($clauses; $needle):
    ($needle != "" and ($needle | contains("cold")))
    or (any($clauses[]; (.neg | not) and (
        ((.key == "tier" or .key == "tag") and (.vals | index("cold") != null))
        or (.key == "op" and (.vals | index("cold_get") != null))
      )));
  def match_clause($e; $c):
    (if $c.key == "family" then [($e.family // "")]
     elif $c.key == "crate" then [($e.crate // "")]
     elif $c.key == "op" then [($e.op // "")]
     elif $c.key == "size" then [(if $e.size == null then "none" else ($e.size | tostring) end)]
     elif $c.key == "role" then [($e.role // "")]
     elif $c.key == "hit_rate" then [(if $e.hit_rate == null then "none" else ($e.hit_rate | tostring) end)]
     elif $c.key == "tier" then [($e.tier // "")]
     elif $c.key == "tag" then ($e.tags // [])
     else [] end) as $hay |
    (any($c.vals[]; . as $v | any($hay[]; . == $v))) as $hit |
    if $c.neg then ($hit | not) else $hit end;
'

cmd_llc_admitted() {
  local raw=${FROST_BENCH_LLC_BYTES:-}
  while (($# > 0)); do
    case $1 in
      --llc-bytes)
        (($# >= 2)) || usage
        raw=$2
        shift 2
        ;;
      *) usage ;;
    esac
  done
  # shellcheck disable=SC2016 # jq variable is intentional.
  "$jq_bin" -n -r --arg raw "$raw" "$JQ_COMMON_DEFS"'if llc_admitted($raw) then "1" else "0" end'
}

cmd_select_sidecar() {
  local pkg_dir=''
  local rel_src=''
  local tags_sidecar=''
  local inv_sidecar=''
  local needle=''
  local tags_expr=''
  local scaling_flag='0'
  local llc_raw=${FROST_BENCH_LLC_BYTES:-}
  local allow_missing=0
  local result=''
  local status=''
  local jq_rc=0

  while (($# > 0)); do
    case $1 in
      --pkg-dir)
        (($# >= 2)) || usage
        pkg_dir=$2
        shift 2
        ;;
      --target)
        (($# >= 2)) || usage
        rel_src=$2
        shift 2
        ;;
      --tags-sidecar)
        (($# >= 2)) || usage
        tags_sidecar=$2
        shift 2
        ;;
      --inv-sidecar)
        (($# >= 2)) || usage
        inv_sidecar=$2
        shift 2
        ;;
      --filter)
        (($# >= 2)) || usage
        needle=$2
        shift 2
        ;;
      --tags)
        (($# >= 2)) || usage
        tags_expr=$2
        shift 2
        ;;
      --scaling)
        (($# >= 2)) || usage
        scaling_flag=$2
        shift 2
        ;;
      --llc-bytes)
        (($# >= 2)) || usage
        llc_raw=$2
        shift 2
        ;;
      --allow-missing-sidecar)
        allow_missing=1
        shift
        ;;
      *) usage ;;
    esac
  done

  if [[ -z $rel_src ]]; then
    usage
  fi
  if [[ -n $pkg_dir ]]; then
    if [[ -z $tags_sidecar ]]; then
      tags_sidecar="$pkg_dir/verification/metadata/bench-tags.json"
    fi
    if [[ -z $inv_sidecar ]]; then
      inv_sidecar="$pkg_dir/verification/metadata/bench-inventory.json"
    fi
  elif [[ -n $inv_sidecar && -z $tags_sidecar ]]; then
    if [[ -f "$(dirname "$inv_sidecar")/bench-tags.json" ]]; then
      tags_sidecar="$(dirname "$inv_sidecar")/bench-tags.json"
    fi
  fi

  if [[ -n $tags_expr && (-z $tags_sidecar || ! -f $tags_sidecar) ]]; then
    printf 'error: BENCH_TAGS requires missing bench-tags.json sidecar: %s\n' \
      "${tags_sidecar:-<unset>}" >&2
    exit 2
  fi

  if [[ -n $tags_sidecar && -f $tags_sidecar ]]; then
    # shellcheck disable=SC2016
    if result=$("$jq_bin" -s -c \
      --arg target "$rel_src" \
      --arg needle "$needle" \
      --arg tags_expr "$tags_expr" \
      --arg scaling_flag "$scaling_flag" \
      --arg llc_raw "$llc_raw" \
      "$JQ_COMMON_DEFS"'
      if length != 1 then
        error("malformed bench-tags.json: expected exactly one JSON document, found \(length)")
      else
        .[0] |
        if (type != "object") or ((.targets | type) != "object") then
          error("malformed bench-tags.json: expected top-level targets object")
        elif ((.targets | has($target)) | not) or ((.targets[$target] | type) != "array") then
          error("malformed bench-tags.json: missing or non-array targets[\($target)]")
        elif any(.targets[$target][]; (type != "object") or ((.name | type) != "string") or ((.name | length) == 0)) then
          error("malformed bench-tags.json: invalid entry in targets[\($target)]")
        else
          (.targets[$target]) as $entries |
          (parse_clauses($tags_expr)) as $clauses |
          (selects_scaling($clauses; $needle; $scaling_flag)) as $allow_scaling |
          (llc_admitted($llc_raw)) as $allow_cold |
          (selects_cold($clauses; $needle)) as $explicit_cold |
          (any($entries[]; .tier == "cold")) as $target_has_cold |
          if $target_has_cold and $explicit_cold and ($allow_cold | not) then
            {status: "cold_requires_llc", cases: []}
          else
            {
              status: "ok",
              cases: (
                [
                  $entries[] |
                  select($needle == "" or (.name | contains($needle))) |
                  select(.tier != "scaling" or $allow_scaling) |
                  select(.tier != "cold" or $allow_cold) |
                  select(. as $e | all($clauses[]; match_clause($e; .))) |
                  .name
                ] | unique
              )
            }
          end
        end
      end
    ' "$tags_sidecar"); then
      :
    else
      jq_rc=$?
      printf 'error: failed to query bench-tags sidecar %s (jq exit %d)\n' "$tags_sidecar" "$jq_rc" >&2
      exit 1
    fi
  elif [[ -n $inv_sidecar && -f $inv_sidecar ]]; then
    # shellcheck disable=SC2016
    if result=$("$jq_bin" -s -c \
      --arg target "$rel_src" \
      --arg needle "$needle" \
      --arg scaling_flag "$scaling_flag" \
      --arg llc_raw "$llc_raw" \
      "$JQ_COMMON_DEFS"'
      if length != 1 then
        error("malformed bench-inventory.json: expected exactly one JSON document, found \(length)")
      else
        .[0] |
        if (type != "object") or ((.targets | type) != "object") then
          error("malformed bench-inventory.json: expected top-level targets object")
        elif ((.targets | has($target)) | not) or ((.targets[$target] | type) != "array") then
          error("malformed bench-inventory.json: missing or non-array targets[\($target)]")
        elif any(.targets[$target][]; (type != "object") or ((.name | type) != "string") or ((.name | length) == 0)) then
          error("malformed bench-inventory.json: invalid entry in targets[\($target)]")
        else
          (.targets[$target]) as $entries |
          (($scaling_flag == "1") or ($needle != "" and ($needle | contains("scaling")))) as $allow_scaling |
          (llc_admitted($llc_raw)) as $allow_cold |
          ($needle != "" and ($needle | contains("cold"))) as $explicit_cold |
          (any($entries[]; .name | endswith(".cold_get"))) as $target_has_cold |
          if $target_has_cold and $explicit_cold and ($allow_cold | not) then
            {status: "cold_requires_llc", cases: []}
          else
            {
              status: "ok",
              cases: (
                [
                  $entries[] |
                  .name |
                  select($needle == "" or contains($needle)) |
                  select((startswith("scaling.") | not) or $allow_scaling) |
                  select((endswith(".cold_get") | not) or $allow_cold)
                ] | unique
              )
            }
          end
        end
      end
    ' "$inv_sidecar"); then
      :
    else
      jq_rc=$?
      printf 'error: failed to query bench-inventory sidecar %s (jq exit %d)\n' "$inv_sidecar" "$jq_rc" >&2
      exit 1
    fi
  else
    if ((allow_missing == 1)); then
      exit 3
    fi
    printf 'error: missing bench-inventory.json and bench-tags.json sidecars for target %s\n' "$rel_src" >&2
    exit 2
  fi

  status=$(printf '%s\n' "$result" | "$jq_bin" -r '.status')
  if [[ $status == cold_requires_llc ]]; then
    printf 'error: %s cold-cache cases require FROST_BENCH_LLC_BYTES >= 65536\n' "$rel_src" >&2
    exit 2
  fi
  printf '%s\n' "$result"
}

cmd_select_listing() {
  local list_file=''
  local needle=''
  local tags_expr=''
  local scaling_flag='0'
  local llc_raw=${FROST_BENCH_LLC_BYTES:-}
  local result=''
  local status=''
  local jq_rc=0

  while (($# > 0)); do
    case $1 in
      --file)
        (($# >= 2)) || usage
        list_file=$2
        shift 2
        ;;
      --filter)
        (($# >= 2)) || usage
        needle=$2
        shift 2
        ;;
      --tags)
        (($# >= 2)) || usage
        tags_expr=$2
        shift 2
        ;;
      --scaling)
        (($# >= 2)) || usage
        scaling_flag=$2
        shift 2
        ;;
      --llc-bytes)
        (($# >= 2)) || usage
        llc_raw=$2
        shift 2
        ;;
      *) usage ;;
    esac
  done

  if [[ -z $list_file || ! -f $list_file ]]; then
    printf 'error: listing file not found: %s\n' "${list_file:-<unset>}" >&2
    exit 2
  fi

  # shellcheck disable=SC2016
  if result=$("$jq_bin" -Rs -c \
    --arg needle "$needle" \
    --arg tags_expr "$tags_expr" \
    --arg scaling_flag "$scaling_flag" \
    --arg llc_raw "$llc_raw" \
    "$JQ_COMMON_DEFS"'
    def parse_meta_opt($raw):
      if ($raw == null) or ($raw == "") then null
      else ($raw | fromjson) end;
    (split("\n") | map(gsub("\r$"; "")) | map(select(startswith("case\t")))) as $raw_lines |
    ($raw_lines | map(
      split("\t") as $cols |
      if ($cols | length) < 3 or ($cols[1] | length) == 0 then
        error("malformed listing row")
      else
        (if ($cols | length) >= 4 then parse_meta_opt($cols[3]) else null end) as $meta |
        if ($meta != null) and (($meta | type) != "object") then
          error("malformed listing metadata JSON for \($cols[1])")
        else
          {
            name: $cols[1],
            meta: $meta,
            tier: (
              if $meta != null and ($meta.tier | type) == "string" then $meta.tier
              elif ($cols[1] | startswith("scaling.")) then "scaling"
              elif ($cols[1] | endswith(".cold_get")) then "cold"
              else "default" end
            )
          }
        end
      end
    )) as $entries |
    if ($tags_expr != "") and any($entries[]; .meta == null) then
      {status: "missing_meta_for_tags", cases: []}
    else
      (parse_clauses($tags_expr)) as $clauses |
      (selects_scaling($clauses; $needle; $scaling_flag)) as $allow_scaling |
      (llc_admitted($llc_raw)) as $allow_cold |
      (selects_cold($clauses; $needle)) as $explicit_cold |
      (any($entries[]; .tier == "cold")) as $target_has_cold |
      if $target_has_cold and $explicit_cold and ($allow_cold | not) then
        {status: "cold_requires_llc", cases: []}
      else
        {
          status: "ok",
          cases: (
            [
              $entries[] |
              select($needle == "" or (.name | contains($needle))) |
              select(.tier != "scaling" or $allow_scaling) |
              select(.tier != "cold" or $allow_cold) |
              select(
                if ($clauses | length) == 0 then true
                else (.meta as $e | all($clauses[]; match_clause($e; .)))
                end
              ) |
              .name
            ] | unique
          )
        }
      end
    end
  ' "$list_file"); then
    :
  else
    jq_rc=$?
    printf 'error: failed to parse benchmark listing %s (jq exit %d)\n' "$list_file" "$jq_rc" >&2
    exit 1
  fi

  status=$(printf '%s\n' "$result" | "$jq_bin" -r '.status')
  if [[ $status == missing_meta_for_tags ]]; then
    printf 'error: --tags preflight requires FROST_BENCH_LIST_META=1 metadata or --inventory-sidecar with bench-tags.json\n' >&2
    exit 2
  fi
  if [[ $status == cold_requires_llc ]]; then
    printf 'error: explicit cold-cache selection requires FROST_BENCH_LLC_BYTES >= 65536\n' >&2
    exit 2
  fi
  printf '%s\n' "$result"
}

main() {
  if (($# < 1)); then
    usage
  fi
  local subcmd=$1
  shift
  case $subcmd in
    llc-admitted) cmd_llc_admitted "$@" ;;
    select-sidecar) cmd_select_sidecar "$@" ;;
    select-listing) cmd_select_listing "$@" ;;
    -h | --help) usage ;;
    *) usage ;;
  esac
}

main "$@"
