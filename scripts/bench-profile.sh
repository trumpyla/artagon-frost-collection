#!/usr/bin/env bash
# Capture the selected single-target release benchmark and its symbols with samply,
# forwarding BENCH_FILTER / BENCH_TAGS / FROST_BENCH_TAGS cleanly, validating
# expected inventory membership, profile integrity, and CSV output, and emitting a
# sanitized frost-bench-profile-observation/v1 receipt + top-symbol hotspot summary
# while keeping raw profiles private.
# Compatible with Bash 3.2+ and 5.x.
set -euo pipefail
export LC_ALL=C

readonly IDENT_RE='^[A-Za-z0-9_][A-Za-z0-9_-]*$'
readonly FILTER_RE='^[A-Za-z0-9_][A-Za-z0-9_.:;=+-]*$'
readonly CSV_HEADER='case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns'

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
cd "$root"

jq_bin=${JQ:-jq}
cargo_bin=${CARGO:-cargo}
rustc_bin=${RUSTC:-rustc}
git_bin=${GIT:-git}
sampler=${SAMPLY:-samply}
bash_bin=${FROST_TEST_BASH:-${BASH:-bash}}
lock_script="$script_dir/bench-lock.sh"

sha256_file() {
  local path=$1
  local out=""
  if command -v sha256sum >/dev/null 2>&1; then
    out=$(sha256sum "$path")
    printf '%s\n' "${out%% *}"
  elif command -v shasum >/dev/null 2>&1; then
    out=$(shasum -a 256 "$path")
    printf '%s\n' "${out%% *}"
  else
    printf 'error: neither sha256sum nor shasum is available\n' >&2
    exit 2
  fi
}

file_bytes() {
  local path=$1
  if [[ ! -f $path ]]; then
    printf '0\n'
    return 0
  fi
  wc -c <"$path" | tr -d ' '
}

has_cr_or_nl() {
  [[ $1 == *$'\r'* || $1 == *$'\n'* ]]
}

is_valid_u64() {
  local raw=$1
  local trimmed=''
  if [[ ! $raw =~ ^[0-9]+$ ]]; then
    return 1
  fi
  trimmed=${raw#"${raw%%[!0]*}"}
  [[ -n $trimmed ]] || trimmed='0'
  if ((${#trimmed} < 20)); then
    return 0
  fi
  if ((${#trimmed} > 20)); then
    return 1
  fi
  [[ ! "s$trimmed" > "s18446744073709551615" ]]
}

validate_tag_expr() {
  local expr=$1
  local rest=$expr
  local clause=''
  local has_more_clauses=0
  local body=''
  local key=''
  local raw_rhs=''
  local rhs=''
  local prefix_neg=0
  local alt_rest=''
  local alt=''
  local has_more_alts=0
  local digits=''
  local trimmed=''

  if has_cr_or_nl "$expr" || [[ ! $expr =~ $FILTER_RE ]]; then
    printf 'error: invalid BENCH_TAGS / FROST_BENCH_TAGS: %q\n' "$expr" >&2
    exit 2
  fi
  while true; do
    if [[ $rest == *';'* ]]; then
      clause=${rest%%;*}
      rest=${rest#*;}
      has_more_clauses=1
    else
      clause=$rest
      rest=''
      has_more_clauses=0
    fi
    if [[ -z $clause ]]; then
      printf 'error: empty clause in BENCH_TAGS / FROST_BENCH_TAGS: %q\n' "$expr" >&2
      exit 2
    fi
    prefix_neg=0
    body=$clause
    if [[ $body == no:* ]]; then
      prefix_neg=1
      body=${body#no:}
    fi
    if [[ $body != *'='* ]]; then
      printf 'error: tag clause missing "=" in %q\n' "$clause" >&2
      exit 2
    fi
    key=${body%%=*}
    raw_rhs=${body#*=}
    if [[ $raw_rhs == *'='* ]]; then
      printf 'error: tag clause contains multiple "=" in %q\n' "$clause" >&2
      exit 2
    fi
    case $key in
      family | crate | op | size | role | hit_rate | tier | tag) ;;
      *)
        printf 'error: unknown tag key %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$key" >&2
        exit 2
        ;;
    esac
    rhs=$raw_rhs
    if [[ $rhs == no:* ]]; then
      if ((prefix_neg == 1)); then
        printf 'error: double negation in tag clause %q\n' "$clause" >&2
        exit 2
      fi
      rhs=${rhs#no:}
    fi
    if [[ -z $rhs ]]; then
      printf 'error: missing value in tag clause %q\n' "$clause" >&2
      exit 2
    fi
    alt_rest=$rhs
    while true; do
      if [[ $alt_rest == *'+'* ]]; then
        alt=${alt_rest%%+*}
        alt_rest=${alt_rest#*+}
        has_more_alts=1
      else
        alt=$alt_rest
        alt_rest=''
        has_more_alts=0
      fi
      if [[ -z $alt || $alt == no:* ]]; then
        printf 'error: invalid value alternative %q in tag clause %q\n' "$alt" "$clause" >&2
        exit 2
      fi
      if [[ ! $alt =~ ^[A-Za-z0-9_.:-]+$ ]]; then
        printf 'error: invalid value token %q in tag clause %q\n' "$alt" "$clause" >&2
        exit 2
      fi
      if [[ $key == size && $alt != none ]]; then
        digits=${alt#n}
        if ! is_valid_u64 "$digits"; then
          printf 'error: invalid size value %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$alt" >&2
          exit 2
        fi
      elif [[ $key == hit_rate && $alt != none ]]; then
        digits=${alt#hit_}
        if [[ ! $digits =~ ^[0-9]+$ ]]; then
          printf 'error: invalid hit_rate value %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$alt" >&2
          exit 2
        fi
        trimmed=${digits#"${digits%%[!0]*}"}
        [[ -n $trimmed ]] || trimmed='0'
        if ((${#trimmed} > 3)) || ((10#$trimmed > 100)); then
          printf 'error: invalid hit_rate value %q in BENCH_TAGS / FROST_BENCH_TAGS\n' "$alt" >&2
          exit 2
        fi
      fi
      ((has_more_alts == 0)) && break
    done
    ((has_more_clauses == 0)) && break
  done
}

resolve_bench_target_meta() {
  local target_name=$1
  local req_pkg=$2
  local metadata=''
  local rows=''
  local count=0
  local pkg=''
  local pkg_dir=''
  local rel_src=''

  metadata=$("$cargo_bin" metadata --format-version 1 --no-deps --locked)
  # shellcheck disable=SC2016
  rows=$(printf '%s\n' "$metadata" | "$jq_bin" -r \
    --arg bench "$target_name" \
    --arg req_pkg "$req_pkg" '
    def slashes: split("\\") | join("/");
    (.workspace_members // []) as $ws |
    [
      .packages[] |
      . as $pkg |
      select(($ws | length) == 0 or ($ws | index($pkg.id) != null)) |
      select($req_pkg == "" or $pkg.name == $req_pkg) |
      (if ($pkg.manifest_path // "") != "" then ($pkg.manifest_path | slashes | rtrimstr("/Cargo.toml")) else "" end) as $dir |
      (.targets // [])[] |
      select((.kind | index("bench") != null) and .name == $bench) |
      (
        if (.src_path // "") != "" and $dir != "" then
          (.src_path | slashes | ltrimstr($dir + "/"))
        else
          "benches/\(.name).rs"
        end
      ) as $rel |
      [$pkg.name, $dir, $rel]
    ] | unique | .[] | @tsv
  ')

  resolved_pkg=''
  resolved_pkg_dir=''
  resolved_rel_src=''
  while IFS=$'\t' read -r pkg pkg_dir rel_src; do
    pkg=${pkg%$'\r'}
    pkg_dir=${pkg_dir%$'\r'}
    rel_src=${rel_src%$'\r'}
    [[ -z $pkg ]] && continue
    count=$((count + 1))
    resolved_pkg=$pkg
    resolved_pkg_dir=$pkg_dir
    resolved_rel_src=$rel_src
  done <<<"$rows"

  if ((count == 0)); then
    if [[ -n $req_pkg ]]; then
      printf 'error: BENCH target %q not found in BENCH_PKG %q\n' "$target_name" "$req_pkg" >&2
    else
      printf 'error: unknown BENCH target (not owned by any workspace package): %q\n' "$target_name" >&2
    fi
    exit 2
  fi
  if ((count > 1)); then
    printf 'error: ambiguous BENCH target %q owned by multiple packages; set BENCH_PKG\n' "$target_name" >&2
    exit 2
  fi
  if [[ -z $resolved_pkg_dir ]]; then
    resolved_pkg_dir="$root/crates/$resolved_pkg"
  fi
}

resolve_expected_cases() {
  local pkg_dir=$1
  local rel_src=$2
  local needle=$3
  local tags_expr=$4
  local scaling_flag=$5
  local inv_sidecar="$pkg_dir/verification/metadata/bench-inventory.json"
  local tags_sidecar="$pkg_dir/verification/metadata/bench-tags.json"
  local allow_cold='0'
  local llc_raw=${FROST_BENCH_LLC_BYTES:-}
  local llc_stripped=$llc_raw
  local llc_trimmed=''

  # Match Rust `raw.trim().parse::<usize>().ok().filter(|&b| b >= 65_536)`.
  while [[ $llc_stripped == [' '$'\t'$'\r'$'\n']* ]]; do
    llc_stripped=${llc_stripped#?}
  done
  while [[ $llc_stripped == *[' '$'\t'$'\r'$'\n'] ]]; do
    llc_stripped=${llc_stripped%?}
  done
  if [[ -n $llc_stripped ]] && is_valid_u64 "$llc_stripped"; then
    llc_trimmed=${llc_stripped#"${llc_stripped%%[!0]*}"}
    [[ -n $llc_trimmed ]] || llc_trimmed='0'
    if ((${#llc_trimmed} > 5)) || ((10#$llc_trimmed >= 65536)); then
      allow_cold='1'
    fi
  fi

  if [[ -n $tags_expr && ! -f $tags_sidecar ]]; then
    printf 'error: tag filter requires missing bench-tags.json sidecar: %s\n' "$tags_sidecar" >&2
    exit 2
  fi

  if [[ -f $tags_sidecar ]]; then
    # shellcheck disable=SC2016
    "$jq_bin" -ec \
      --arg target "$rel_src" \
      --arg needle "$needle" \
      --arg tags_expr "$tags_expr" \
      --arg scaling_flag "$scaling_flag" \
      --arg cold_flag "$allow_cold" '
      def strip_leading_zeros:
        if test("^0+$") then "0" else sub("^0+"; "") end;
      def norm_val($k; $v):
        if $k == "size" and $v != "none" then ($v | ltrimstr("n") | strip_leading_zeros)
        elif $k == "hit_rate" and $v != "none" then ($v | ltrimstr("hit_") | strip_leading_zeros)
        else $v end;
      def parse_clauses:
        if $tags_expr == "" then [] else
          ($tags_expr | split(";") | map(
            (startswith("no:")) as $pn |
            (if $pn then ltrimstr("no:") else . end) as $body |
            ($body | split("=")) as $kv |
            ($kv[0]) as $k |
            ($kv[1] | startswith("no:")) as $rn |
            (if $rn then ($kv[1] | ltrimstr("no:")) else $kv[1] end) as $rhs |
            {key: $k, neg: ($pn or $rn), vals: ($rhs | split("+") | map(norm_val($k; .)))}
          ))
        end;
      def selects_scaling($clauses):
        ($scaling_flag == "1")
        or ($needle != "" and ($needle | contains("scaling")))
        or (any($clauses[]; (.neg | not) and (
            (.key == "tier" and (.vals | index("scaling") != null))
            or (.key == "tag" and any(.vals[]; . == "scaling" or . == "non_pow2" or . == "string_key"))
            or (.key == "size" and any(.vals[]; . == "256" or . == "1000" or . == "4095" or . == "4097" or . == "10000" or . == "50000"))
            or (.key == "family" and any(.vals[]; endswith("_str")))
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
      (parse_clauses) as $clauses |
      (selects_scaling($clauses)) as $allow_scaling |
      ($cold_flag == "1") as $allow_cold |
      [
        (.targets[$target] // [])[] |
        select($needle == "" or (.name | contains($needle))) |
        select(.tier != "scaling" or $allow_scaling) |
        select(.tier != "cold" or $allow_cold) |
        select(. as $e | all($clauses[]; match_clause($e; .))) |
        .name
      ] | unique
    ' "$tags_sidecar"
    return 0
  fi

  if [[ -f $inv_sidecar ]]; then
    # shellcheck disable=SC2016
    "$jq_bin" -ec \
      --arg target "$rel_src" \
      --arg needle "$needle" \
      --arg scaling_flag "$scaling_flag" \
      --arg cold_flag "$allow_cold" '
      (($scaling_flag == "1") or ($needle != "" and ($needle | contains("scaling")))) as $allow_scaling |
      ($cold_flag == "1") as $allow_cold |
      [
        (.targets[$target] // [])[] |
        .name |
        select($needle == "" or contains($needle)) |
        select((startswith("scaling.") | not) or $allow_scaling) |
        select((endswith(".cold_get") | not) or $allow_cold)
      ] | unique
    ' "$inv_sidecar"
    return 0
  fi

  printf 'error: missing bench-inventory.json and bench-tags.json sidecars under %s/verification/metadata\n' "$pkg_dir" >&2
  exit 2
}

sanitize_allowlisted_token() {
  local val=$1
  local re=$2
  local fallback=$3
  val=${val%$'\r'}
  if [[ -n $val && ! $val == *$'\n'* && $val =~ $re ]]; then
    printf '%s\n' "$val"
  else
    printf '%s\n' "$fallback"
  fi
}

collect_host_meta() {
  local raw_os=''
  local raw_arch=''
  local raw_rev=''
  local raw_rustc=''
  local raw_target=''
  local raw_samply=''
  local rustc_line1=''

  observed_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  raw_os=$(uname -s 2>/dev/null || printf 'unknown')
  raw_arch=$(uname -m 2>/dev/null || printf 'unknown')
  os_name=$(sanitize_allowlisted_token "$raw_os" '^[A-Za-z0-9_.-]{1,32}$' 'unknown')
  arch_name=$(sanitize_allowlisted_token "$raw_arch" '^[A-Za-z0-9_.-]{1,32}$' 'unknown')

  if "$git_bin" rev-parse HEAD >/dev/null 2>&1; then
    raw_rev=$("$git_bin" rev-parse HEAD 2>/dev/null || printf 'unknown')
    source_revision=$(sanitize_allowlisted_token "$raw_rev" '^[0-9a-f]{40}$' 'unknown')
    if [[ -n $("$git_bin" status --porcelain 2>/dev/null) ]]; then
      source_dirty=true
    else
      source_dirty=false
    fi
  else
    source_revision="unknown"
    source_dirty=true
  fi

  raw_rustc=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\n')
  raw_target=$(printf '%s\n' "$raw_rustc" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p')
  target_triple=$(sanitize_allowlisted_token "$raw_target" '^[A-Za-z0-9_.-]{1,64}$' 'unknown')

  rustc_line1=$(printf '%s\n' "$raw_rustc" | sed -n '1p')
  rustc_line1=${rustc_line1%$'\r'}
  if [[ $rustc_line1 =~ ^(rustc\ [0-9]+\.[0-9]+\.[0-9]+([A-Za-z0-9._+-]*)?) ]]; then
    rustc_version="${BASH_REMATCH[1]}"
  else
    rustc_version="rustc unknown"
  fi

  if command -v "$sampler" >/dev/null 2>&1; then
    raw_samply=$("$sampler" --version 2>/dev/null | sed -n '1p' || printf '')
    raw_samply=${raw_samply%$'\r'}
    if [[ $raw_samply =~ ^(samply\ [0-9]+\.[0-9]+\.[0-9]+([A-Za-z0-9._+-]*)?) ]]; then
      samply_version="${BASH_REMATCH[1]}"
    else
      samply_version="samply unknown"
    fi
  else
    samply_version="unavailable"
  fi
}

# Extract strictly allowlisted top leaf symbols from a processed Firefox Profiler / samply
# JSON archive. Uses literal root/home/host matching (never regex interpolation) and buckets
# any path-like, hostname, UUID, or unrecognized value wholesale to <redacted> or <unresolved>.
# Propagates gzip/jq/schema errors cleanly rather than swallowing them.
extract_top_symbols() {
  local archive_path=$1
  local home_dir=${HOME:-}
  local user_name=${USER:-}
  local host_full=''
  local host_short=''

  host_full=$(hostname 2>/dev/null || true)
  host_full=${host_full%$'\r'}
  host_short=${host_full%%.*}

  # shellcheck disable=SC2016
  gzip -dc "$archive_path" | "$jq_bin" -ec \
    --arg root "$root" \
    --arg home "$home_dir" \
    --arg user "$user_name" \
    --arg host_full "$host_full" \
    --arg host_short "$host_short" '
    def req_array_or_null($v; $lbl):
      if $v == null or ($v | type) == "array" then ($v // [])
      else error("unsupported_symbol_table_shape: \($lbl) is not an array") end;
    def sanitize_sym:
      if type != "string" then "<unresolved>"
      else
        . as $raw |
        if ($raw | length) == 0 or $raw == "unknown" or ($raw | test("^0x[0-9a-fA-F]+$")) then
          "<unresolved>"
        elif ($root != "" and ($raw | contains($root)))
          or ($home != "" and ($raw | contains($home)))
          or ($host_full != "" and ($host_full | length) >= 3 and ($raw | contains($host_full)))
          or ($host_short != "" and ($host_short | length) >= 3 and ($raw | contains($host_short)))
          or ($user != "" and ($user | length) >= 3 and $raw == $user)
          or ($raw | contains("/"))
          or ($raw | contains("\\"))
          or ($raw | contains("@"))
          or ($raw | test("[[:cntrl:]]"))
          or ($raw | test("(?i)^(https?|file)://"))
          or ($raw | test("[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"))
          or ($raw | test("[0-9]{4}-[0-9]{2}-[0-9]{2}"))
          or ($raw | test("(^|[^0-9])([0-9]{1,3}\\.){3}[0-9]{1,3}([^0-9]|$)"))
        then
          "<redacted>"
        else
          ($raw | sub("\\.llvm\\.[0-9]+$"; "")) as $clean |
          if ($clean | length) > 180 then
            "<unresolved>"
          elif ($clean | test("^[_A-Za-z][_A-Za-z0-9]*(::([_A-Za-z][_A-Za-z0-9]*|\\{\\{closure\\}\\}|\\{\\{vtable\\}\\}))*$")) then
            $clean
          elif ($clean | contains("::"))
            and (($clean | contains(".")) | not)
            and ($clean | test("^[<]?[_A-Za-z][_A-Za-z0-9:<>(), *&\\[\\]{}+>-]{0,179}$"))
            and (($clean | test("-[^>]")) | not)
            and (($clean | test("-$")) | not)
          then
            $clean
          elif ($clean | contains(".")) or ($clean | contains("-")) then
            "<redacted>"
          else
            "<unresolved>"
          end
        end
      end;

    if (.threads | type) != "array" then
      error("unsupported_profile_shape: missing threads array")
    else
      [
        .threads[] |
        . as $t |
        (req_array_or_null(($t.stringArray // $t.stringTable); "stringArray")) as $strs |
        (req_array_or_null($t.stackTable.frame; "stackTable.frame")) as $sframes |
        (req_array_or_null($t.frameTable.func; "frameTable.func")) as $ffuncs |
        (req_array_or_null($t.funcTable.name; "funcTable.name")) as $fnames |
        (req_array_or_null($t.samples.stack; "samples.stack")) as $stacks |
        select(($strs | length) > 0 and ($sframes | length) > 0 and ($ffuncs | length) > 0 and ($fnames | length) > 0 and ($stacks | length) > 0) |
        $stacks[] |
        select(type == "number") |
        ($sframes[.] // null) as $fr |
        select($fr != null and ($fr | type) == "number") |
        ($ffuncs[$fr] // null) as $fn |
        select($fn != null and ($fn | type) == "number") |
        ($fnames[$fn] // null) as $si |
        select($si != null and ($si | type) == "number") |
        ($strs[$si] // "unknown") |
        sanitize_sym
      ] as $leafs |
      if ($leafs | length) == 0 then
        {has_resolved_symbols: false, top_symbols: []}
      else
        ($leafs | length) as $tot |
        ($leafs | sort | group_by(.) | map({
          symbol: .[0],
          samples: length,
          pct: (((length * 10000 / $tot) | round) / 100)
        }) | sort_by(-.samples, .symbol) | .[0:15]) as $top |
        {
          has_resolved_symbols: any($top[]; .symbol != "<unresolved>" and .symbol != "<redacted>"),
          top_symbols: $top
        }
      end
    end
  '
}

write_observation() {
  local out_path=$1
  local kind=$2
  local status=$3
  local reason_json=$4
  local pkg_name=$5
  local bench_name=$6
  local symbolic_cmd=$7
  local selectors_json=$8
  local case_names_json=$9
  local proc_exit=${10}
  local thread_count=${11}
  local sample_total=${12}
  local archive_bytes=${13}
  local archive_sha_json=${14}
  local perf_smoke_json=${15}
  local effective_mode=${16}
  local top_symbols_json=${17}

  # Never emit usernames, hostnames, absolute checkout paths, or raw command lines.
  # shellcheck disable=SC2016
  "$jq_bin" -n \
    --arg schema "frost-bench-profile-observation/v1" \
    --arg kind "$kind" \
    --arg status "$status" \
    --argjson reason "$reason_json" \
    --arg effective_mode "$effective_mode" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg target "$target_triple" \
    --arg os "$os_name" \
    --arg arch "$arch_name" \
    --arg rustc_ver "$rustc_version" \
    --arg samply_ver "$samply_version" \
    --arg pkg "$pkg_name" \
    --arg bench "$bench_name" \
    --arg symbolic_cmd "$symbolic_cmd" \
    --argjson selectors "$selectors_json" \
    --argjson cases "$case_names_json" \
    --argjson exit_code "$proc_exit" \
    --argjson threads "$thread_count" \
    --argjson samples "$sample_total" \
    --argjson bytes "$archive_bytes" \
    --argjson sha "$archive_sha_json" \
    --argjson perf_smoke "$perf_smoke_json" \
    --argjson top_symbols "$top_symbols_json" \
    '{
      schema: $schema,
      kind: $kind,
      status: $status,
      reason: $reason,
      effective_mode: $effective_mode,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      target: $target,
      os: $os,
      arch: $arch,
      rustc_version: $rustc_ver,
      samply_version: $samply_ver,
      bench_pkg: $pkg,
      bench_target: $bench,
      selectors: $selectors,
      symbolic_command: $symbolic_cmd,
      case_names: $cases,
      process_exit_code: $exit_code,
      thread_count: $threads,
      sample_total: $samples,
      archive_bytes: $bytes,
      archive_sha256: $sha,
      perf_stat_smoke: $perf_smoke,
      top_symbols: $top_symbols,
      raw_profile_policy: "private_scratch_do_not_publish"
    }' >"$out_path"
}

validate_profile_archive() {
  local archive_path=$1
  if [[ ! -s $archive_path ]]; then
    printf 'missing_or_empty_archive\n'
    return 1
  fi
  if ! gzip -t "$archive_path" >/dev/null 2>&1; then
    printf 'invalid_gzip_archive\n'
    return 1
  fi
  local counts=""
  # shellcheck disable=SC2016
  if ! counts=$(gzip -dc "$archive_path" | "$jq_bin" -e '
    if (.threads | type) != "array" then
      error("missing threads array")
    else
      ([ .threads[]
         | ((.samples.length // (if (.samples.time | type) == "array" then (.samples.time | length) else 0 end) // 0))
       ] | add // 0) as $samples |
      {threads: (.threads | length), samples: $samples}
    end
  ' 2>/dev/null); then
    printf 'malformed_profile_json\n'
    return 1
  fi
  local samples=0
  samples=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
  if ((samples <= 0)); then
    printf 'zero_profile_samples\n'
    return 1
  fi
  printf '%s\n' "$counts"
  return 0
}

mode="profile"
if [[ ${1:-} == --smoke ]]; then
  mode="smoke"
  shift
fi
if (($# > 0)); then
  printf 'error: unexpected argument: %s\n' "$1" >&2
  exit 2
fi

if ! command -v "$jq_bin" >/dev/null 2>&1; then
  echo 'jq is required for bench-profile receipt validation.' >&2
  exit 2
fi

if [[ $mode == smoke ]]; then
  collect_host_meta
  mkdir -p target/bench-profiles
  report=$(mktemp -d "target/bench-profiles/smoke.XXXXXXXX")
  if ! command -v "$sampler" >/dev/null 2>&1; then
    write_observation "$report/observation.json" "permission_smoke" "not_available" '"samply_not_installed"' \
      "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" 1 0 0 0 "null" '"unavailable"' "smoke" "[]"
    printf 'Install samply to capture an optional CPU profile (receipt: %s/observation.json).\n' "$report" >&2
    exit 1
  fi
  perf_smoke_json='"unavailable"'
  if [[ $os_name == Linux ]] && command -v perf >/dev/null 2>&1; then
    if perf stat -e task-clock -- true >/dev/null 2>&1; then
      perf_smoke_json='"passed"'
    else
      perf_smoke_json='"permission_denied_or_failed"'
    fi
  fi
  smoke_target=${SMOKE_CMD:-true}
  smoke_rc=0
  if "$sampler" record --save-only -o "$report/smoke.json.gz" -- "$smoke_target" >"$report/smoke.log" 2>&1; then
    smoke_rc=0
  else
    smoke_rc=$?
  fi
  if ((smoke_rc != 0)); then
    write_observation "$report/observation.json" "permission_smoke" "failed" '"samply_permission_or_exec_failed"' \
      "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" "$smoke_rc" 0 0 0 "null" "$perf_smoke_json" "smoke" "[]"
    printf 'samply smoke failed with exit %s; receipt written to %s/observation.json\n' "$smoke_rc" "$report" >&2
    exit "$smoke_rc"
  fi
  counts=""
  if ! counts=$(validate_profile_archive "$report/smoke.json.gz"); then
    archive_bytes=$(file_bytes "$report/smoke.json.gz")
    archive_sha_json="null"
    if [[ -f "$report/smoke.json.gz" ]]; then
      sha=$(sha256_file "$report/smoke.json.gz")
      archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
    fi
    reason_json=$(printf '%s' "$counts" | "$jq_bin" -R .)
    write_observation "$report/observation.json" "permission_smoke" "invalid" "$reason_json" \
      "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke" "[]"
    printf 'samply smoke archive invalid (%s)\n' "$counts" >&2
    exit 1
  fi
  thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
  sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
  archive_bytes=$(file_bytes "$report/smoke.json.gz")
  sha=$(sha256_file "$report/smoke.json.gz")
  archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  write_observation "$report/observation.json" "permission_smoke" "measured" "null" \
    "" "smoke" "samply record --save-only -- <smoke-workload>" '{}' "[]" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "$perf_smoke_json" "smoke" "[]"
  printf 'Smoke receipt written to %s/observation.json\n' "$report"
  exit 0
fi

bench=${BENCH:-ordered_sets}
bench_pkg=${BENCH_PKG:-}
raw_bench_filter=${BENCH_FILTER:-}
raw_frost_filter=${FROST_BENCH_FILTER:-}
raw_bench_tags=${BENCH_TAGS:-}
raw_frost_tags=${FROST_BENCH_TAGS:-}
raw_bench_scaling=${BENCH_SCALING:-}
raw_frost_scaling=${FROST_BENCH_SCALING:-}

if has_cr_or_nl "$bench" || [[ ! $bench =~ $IDENT_RE ]]; then
  printf 'error: invalid BENCH target name: %q\n' "$bench" >&2
  exit 2
fi
if [[ -n $bench_pkg ]] && { has_cr_or_nl "$bench_pkg" || [[ ! $bench_pkg =~ $IDENT_RE ]]; }; then
  printf 'error: invalid BENCH_PKG name: %q\n' "$bench_pkg" >&2
  exit 2
fi
if [[ -n $raw_bench_filter && -n $raw_frost_filter && $raw_bench_filter != "$raw_frost_filter" ]]; then
  printf 'error: BENCH_FILTER (%q) disagrees with FROST_BENCH_FILTER (%q)\n' \
    "$raw_bench_filter" "$raw_frost_filter" >&2
  exit 2
fi
effective_filter=${raw_bench_filter:-$raw_frost_filter}
if [[ -n $effective_filter ]] && { has_cr_or_nl "$effective_filter" || [[ ! $effective_filter =~ $FILTER_RE ]]; }; then
  printf 'error: invalid BENCH_FILTER / FROST_BENCH_FILTER: %q\n' "$effective_filter" >&2
  exit 2
fi
if [[ -n $raw_bench_tags && -n $raw_frost_tags && $raw_bench_tags != "$raw_frost_tags" ]]; then
  printf 'error: BENCH_TAGS (%q) disagrees with FROST_BENCH_TAGS (%q)\n' \
    "$raw_bench_tags" "$raw_frost_tags" >&2
  exit 2
fi
effective_tags=${raw_bench_tags:-$raw_frost_tags}
if [[ -n $effective_tags ]]; then
  validate_tag_expr "$effective_tags"
fi
if [[ -n $raw_bench_scaling && $raw_bench_scaling != 0 && $raw_bench_scaling != 1 ]]; then
  printf 'error: BENCH_SCALING must be empty, 0, or 1: %q\n' "$raw_bench_scaling" >&2
  exit 2
fi
if [[ -n $raw_frost_scaling && $raw_frost_scaling != 0 && $raw_frost_scaling != 1 ]]; then
  printf 'error: FROST_BENCH_SCALING must be empty, 0, or 1: %q\n' "$raw_frost_scaling" >&2
  exit 2
fi
if [[ -n $raw_bench_scaling && -n $raw_frost_scaling && $raw_bench_scaling != "$raw_frost_scaling" ]]; then
  printf 'error: BENCH_SCALING (%q) disagrees with FROST_BENCH_SCALING (%q)\n' \
    "$raw_bench_scaling" "$raw_frost_scaling" >&2
  exit 2
fi
effective_scaling=${raw_bench_scaling:-$raw_frost_scaling}

effective_mode="full"
if [[ -n $effective_filter || -n $effective_tags ]]; then
  effective_mode="filtered"
fi

if ! command -v "$sampler" >/dev/null 2>&1; then
  collect_host_meta
  mkdir -p target/bench-profiles
  report=$(mktemp -d "target/bench-profiles/$bench.XXXXXXXX")
  # shellcheck disable=SC2016
  selectors_json=$("$jq_bin" -n \
    --arg pkg "$bench_pkg" \
    --arg bench "$bench" \
    --arg filter "$effective_filter" \
    --arg tags "$effective_tags" \
    --arg scaling "$effective_scaling" \
    '{BENCH_PKG: $pkg, BENCH: $bench, BENCH_FILTER: $filter, FROST_BENCH_TAGS: $tags, BENCH_SCALING: $scaling}')
  write_observation "$report/observation.json" "bench_profile" "not_available" '"samply_not_installed"' \
    "$bench_pkg" "$bench" "make bench-profile BENCH=$bench FROST_KACHE=0" "$selectors_json" "[]" 1 0 0 0 "null" "null" "$effective_mode" "[]"
  printf 'Install samply to capture an optional CPU profile (receipt: %s/observation.json).\n' "$report" >&2
  exit 1
fi

# Participate in the shared host lock unless verified-held reentrantly or explicitly bypassed.
if [[ ${FROST_BENCH_LOCK_BYPASS:-0} != 1 ]]; then
  if [[ ! -f $lock_script ]]; then
    printf 'error: missing shared benchmark lock helper: %s\n' "$lock_script" >&2
    exit 2
  fi
  if ! "$bash_bin" "$lock_script" --check-held; then
    exec "$bash_bin" "$lock_script" -- "$bash_bin" "$0"
  fi
fi

collect_host_meta
resolve_bench_target_meta "$bench" "$bench_pkg"
bench_pkg=$resolved_pkg

expected_cases_json=$(resolve_expected_cases "$resolved_pkg_dir" "$resolved_rel_src" \
  "$effective_filter" "$effective_tags" "$effective_scaling")
expected_case_count=$(printf '%s\n' "$expected_cases_json" | "$jq_bin" 'length')
if ((expected_case_count == 0)); then
  printf 'error: selectors matched zero expected benchmark cases for %s/%s (BENCH_FILTER=%q BENCH_TAGS=%q)\n' \
    "$bench_pkg" "$bench" "$effective_filter" "$effective_tags" >&2
  exit 2
fi

# shellcheck disable=SC2016
selectors_json=$("$jq_bin" -n \
  --arg pkg "$bench_pkg" \
  --arg bench "$bench" \
  --arg filter "$effective_filter" \
  --arg tags "$effective_tags" \
  --arg scaling "$effective_scaling" \
  '{BENCH_PKG: $pkg, BENCH: $bench, BENCH_FILTER: $filter, FROST_BENCH_TAGS: $tags, BENCH_SCALING: $scaling}')

mkdir -p target/bench-profiles
report=$(mktemp -d "target/bench-profiles/$bench.XXXXXXXX")
printf 'Recording files in %s\n' "$report"
export CARGO_PROFILE_BENCH_DEBUG=line-tables-only
"$cargo_bin" bench --locked --all-features -p "$bench_pkg" --bench "$bench" \
  --no-run --message-format=json-render-diagnostics >"$report/artifacts.jsonl"
# $bench in the expression is jq's bound argument.
# shellcheck disable=SC2016
binary=$("$jq_bin" -ser --arg bench "$bench" '
  [.[] | select(.reason == "compiler-artifact" and .target.name == $bench and
    (.target.kind | index("bench")) and .executable != null) | .executable] | unique |
  if length == 1 then .[0] else error("expected one benchmark executable") end
' "$report/artifacts.jsonl")

symbolic_cmd="make bench-profile BENCH_PKG=$bench_pkg BENCH=$bench"
if [[ -n $effective_filter ]]; then
  symbolic_cmd="$symbolic_cmd BENCH_FILTER=$effective_filter"
fi
if [[ -n $effective_tags ]]; then
  symbolic_cmd="$symbolic_cmd FROST_BENCH_TAGS=$effective_tags"
fi
if [[ $effective_scaling == 1 ]]; then
  symbolic_cmd="$symbolic_cmd BENCH_SCALING=1"
fi
symbolic_cmd="$symbolic_cmd FROST_KACHE=0"

sampler_rc=0
if (
  unset FROST_BENCH_LIST FROST_BENCH_QUICK FROST_BENCH_FILTER FROST_BENCH_TAGS FROST_BENCH_SCALING
  export FROST_BENCH_PKG="$bench_pkg"
  if [[ -n $effective_filter ]]; then
    export FROST_BENCH_FILTER="$effective_filter"
  fi
  if [[ -n $effective_tags ]]; then
    export FROST_BENCH_TAGS="$effective_tags"
  fi
  if [[ $effective_scaling == 1 ]]; then
    export FROST_BENCH_SCALING=1
  fi
  "$sampler" record --save-only -o "$report/profile.json.gz" -- "$binary"
) >"$report/bench.csv"; then
  sampler_rc=0
else
  sampler_rc=$?
fi

if ((sampler_rc != 0)); then
  write_observation "$report/observation.json" "bench_profile" "failed" '"samply_record_failed"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" "$sampler_rc" 0 0 0 "null" "null" "$effective_mode" "[]"
  printf 'samply exited with status %s\n' "$sampler_rc" >&2
  exit "$sampler_rc"
fi

if [[ ! -s $report/bench.csv ]]; then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"empty_bench_csv"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 0 "null" "null" "$effective_mode" "[]"
  echo 'Benchmark produced empty CSV output.' >&2
  exit 1
fi

csv_check=""
# shellcheck disable=SC2016
if ! csv_check=$("$jq_bin" -Rs \
  --arg expected_hdr "$CSV_HEADER" \
  --argjson expected_cases "$expected_cases_json" '
  (split("\n") | map(gsub("\r$"; "")) | map(select(length > 0))) as $lines |
  if ($lines | length) == 0 then
    {ok: false, reason: "empty_bench_csv"}
  elif any($lines[]; startswith("#")) then
    {ok: false, reason: "unexpected_comment_or_quick_marker_in_profile_csv"}
  elif any($lines[]; startswith("case\t")) then
    {ok: false, reason: "inventory_output_in_profile_csv"}
  elif $lines[0] != $expected_hdr then
    {ok: false, reason: "missing_or_unrecognized_bench_csv_header"}
  else
    ($lines[1:] | map(split(","))) as $data |
    if ($data | length) == 0 then
      {ok: false, reason: "zero_timed_csv_rows"}
    elif any($data[];
      (length != 12)
      or ((.[0] | length) == 0)
      or (.[1] | test("^[1-9][0-9]*$") | not)
      or (any(.[2:][]; (test("^[0-9]+(\\.[0-9]+)?$") | not)))
      or ((.[2] | tonumber) <= 0)
      or ((.[3] | tonumber) < 0)
      or ((.[4] | tonumber) <= 0)
    ) then
      {ok: false, reason: "malformed_bench_csv"}
    else
      ($data | map(.[0])) as $raw_names |
      ($raw_names | unique) as $uniq_names |
      if ($raw_names | length) != ($uniq_names | length) then
        {ok: false, reason: "duplicate_bench_csv_rows"}
      elif any($uniq_names[]; . as $n | ($expected_cases | index($n)) == null) then
        {ok: false, reason: "unexpected_bench_csv_case"}
      elif any($expected_cases[]; . as $n | ($uniq_names | index($n)) == null) then
        {ok: false, reason: "missing_expected_bench_csv_case"}
      else
        {ok: true, reason: null}
      end
    end
  end
' "$report/bench.csv"); then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"malformed_bench_csv"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 0 "null" "null" "$effective_mode" "[]"
  echo 'Benchmark CSV validation failed.' >&2
  exit 1
fi

csv_ok=$(printf '%s\n' "$csv_check" | "$jq_bin" -r '.ok')
if [[ $csv_ok != true ]]; then
  csv_reason=$(printf '%s\n' "$csv_check" | "$jq_bin" -r '.reason')
  reason_json=$(printf '%s' "$csv_reason" | "$jq_bin" -R .)
  archive_bytes=$(file_bytes "$report/profile.json.gz")
  archive_sha_json="null"
  if [[ -f $report/profile.json.gz ]]; then
    sha=$(sha256_file "$report/profile.json.gz")
    archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  fi
  write_observation "$report/observation.json" "bench_profile" "invalid" "$reason_json" \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "[]" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "[]"
  printf 'Benchmark CSV invalid (%s): recorded rows do not match expected selection.\n' "$csv_reason" >&2
  exit 1
fi
# Emit only validated inventory case IDs, never raw unchecked CSV strings.
case_names_json=$expected_cases_json

counts=""
if ! counts=$(validate_profile_archive "$report/profile.json.gz"); then
  archive_bytes=$(file_bytes "$report/profile.json.gz")
  archive_sha_json="null"
  if [[ -f $report/profile.json.gz ]]; then
    sha=$(sha256_file "$report/profile.json.gz")
    archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)
  fi
  reason_json=$(printf '%s' "$counts" | "$jq_bin" -R .)
  write_observation "$report/observation.json" "bench_profile" "invalid" "$reason_json" \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 0 0 "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "[]"
  printf 'samply profile archive validation failed: %s\n' "$counts" >&2
  exit 1
fi

thread_count=$(printf '%s\n' "$counts" | "$jq_bin" -r '.threads')
sample_total=$(printf '%s\n' "$counts" | "$jq_bin" -r '.samples')
archive_bytes=$(file_bytes "$report/profile.json.gz")
sha=$(sha256_file "$report/profile.json.gz")
archive_sha_json=$(printf '%s' "$sha" | "$jq_bin" -R .)

sym_extract=""
if ! sym_extract=$(extract_top_symbols "$report/profile.json.gz"); then
  write_observation "$report/observation.json" "bench_profile" "invalid" '"symbol_extraction_failed"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "[]"
  printf 'error: failed to extract symbols from profile archive %s/profile.json.gz\n' "$report" >&2
  exit 1
fi

has_resolved=$(printf '%s\n' "$sym_extract" | "$jq_bin" -r '.has_resolved_symbols')
top_symbols_json=$(printf '%s\n' "$sym_extract" | "$jq_bin" -c '.top_symbols')

if [[ $has_resolved != true ]]; then
  printf '# Profile has samples but zero resolved symbols (unsymbolicated)\n' >"$report/top-symbols.tsv"
  write_observation "$report/observation.json" "bench_profile" "unsymbolicated" '"no_resolved_symbols"' \
    "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "$top_symbols_json"
  printf 'Sanitized receipt (unsymbolicated): %s/observation.json\n' "$report"
  printf 'Sanitized hotspots: %s/top-symbols.tsv\n' "$report"
  exit 0
fi

# Write sanitized top-symbol hotspot table alongside observation.json.
# shellcheck disable=SC2016
printf '%s\n' "$top_symbols_json" | "$jq_bin" -r '
  (["samples", "pct", "symbol"] | @tsv),
  (.[] | [(.samples | tostring), "\(.pct)%", .symbol] | @tsv)
' >"$report/top-symbols.tsv"

write_observation "$report/observation.json" "bench_profile" "measured" "null" \
  "$bench_pkg" "$bench" "$symbolic_cmd" "$selectors_json" "$case_names_json" 0 "$thread_count" "$sample_total" "$archive_bytes" "$archive_sha_json" "null" "$effective_mode" "$top_symbols_json"
printf 'Sanitized receipt: %s/observation.json\n' "$report"
printf 'Sanitized hotspots: %s/top-symbols.tsv\n' "$report"
printf 'Open with: samply load "%s/profile.json.gz"\n' "$report"
