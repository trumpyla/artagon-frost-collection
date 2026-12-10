#!/usr/bin/env bash
# Transfer-inclusive Linux CI kache A/B experiment driver for frost-q5l.
# Targets Bash 3.2+ and requires jq (zero Python). Never mutates ci.yml.
set -euo pipefail
export LC_ALL=C

script_dir=$(cd "$(dirname "$0")" && pwd -P)
root=${FROST_REPO_ROOT:-$(cd "$script_dir/.." && pwd -P)}
cargo_bin=${CARGO:-cargo}
rustc_bin=${RUSTC:-rustc}
make_bin=${MAKE:-make}
kache_bin_default=${KACHE:-kache}
jq_bin=${JQ:-jq}
git_bin=${GIT:-git}

usage() {
  cat >&2 <<'EOF'
Usage:
  scripts/kache-ci-experiment.sh cache-key --workload <canary|host-ci> --round <n> --run-id <id> --attempt <n>
  scripts/kache-ci-experiment.sh run-arm --arm <plain|cold|warm> --round <n> --workload <canary|host-ci> --output <path> [options]
  scripts/kache-ci-experiment.sh finalize-cold --input <path> --output <path> --save-ms <int> --save-status <str> --service-bytes <int|null> [--service-bytes-status <measured|unavailable>]
  scripts/kache-ci-experiment.sh evaluate --output <path> [--assumed-hit-rate <float>] [--min-rounds <int>] <arm.json>...
EOF
}

require_tool() {
  local tool=$1
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'error: required tool not found: %s\n' "$tool" >&2
    exit 2
  fi
}

now_ms() {
  local t=""
  t=$(date +%s%3N 2>/dev/null || true)
  if [[ $t =~ ^[0-9]+$ ]]; then
    printf '%s\n' "$t"
  else
    printf '%s\n' "$(($(date +%s) * 1000))"
  fi
}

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

dir_bytes() {
  local dir=$1
  if [[ ! -d $dir ]]; then
    printf '0\n'
    return 0
  fi
  local kib=""
  kib=$(du -sk "$dir" | awk '{print $1}')
  if [[ $kib =~ ^[0-9]+$ ]]; then
    printf '%s\n' "$((kib * 1024))"
  else
    printf '0\n'
  fi
}

collect_env() {
  observed_at=$(date -u '+%Y-%m-%dT%H:%M:%SZ')
  if "$git_bin" -C "$root" rev-parse HEAD >/dev/null 2>&1; then
    source_revision=$("$git_bin" -C "$root" rev-parse HEAD)
    if [[ -n $("$git_bin" -C "$root" status --porcelain 2>/dev/null) ]]; then
      source_dirty=true
    else
      source_dirty=false
    fi
  else
    source_revision="unknown"
    source_dirty=true
  fi
  rustc_verbose=$("$rustc_bin" -vV 2>/dev/null || printf 'rustc unknown\nhost: unknown\nrelease: unknown\n')
  target_triple=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("host: ")) | sub("^host: "; "")' | sed -n '1p')
  [[ -n $target_triple ]] || target_triple="unknown"
  rustc_release=$(printf '%s\n' "$rustc_verbose" | "$jq_bin" -rR 'select(startswith("release: ")) | sub("^release: "; "")' | sed -n '1p')
  [[ -n $rustc_release ]] || rustc_release="unknown"
  cargo_version=$("$cargo_bin" --version 2>/dev/null | sed -n '1p' || printf 'cargo unknown')
  if [[ -f "$root/Cargo.lock" ]]; then
    lock_sha=$(sha256_file "$root/Cargo.lock")
  else
    lock_sha="missing"
  fi
  if [[ -f "$root/.config/kache.toml" ]]; then
    cfg_sha=$(sha256_file "$root/.config/kache.toml")
  else
    cfg_sha="missing"
  fi
}

cmd_cache_key() {
  require_tool "$jq_bin"
  local workload="" round="" run_id="" attempt="1"
  while (($# > 0)); do
    case $1 in
      --workload)
        (($# >= 2)) || {
          printf 'error: --workload requires a value\n' >&2
          exit 2
        }
        workload=$2
        shift 2
        ;;
      --round)
        (($# >= 2)) || {
          printf 'error: --round requires a value\n' >&2
          exit 2
        }
        round=$2
        shift 2
        ;;
      --run-id)
        (($# >= 2)) || {
          printf 'error: --run-id requires a value\n' >&2
          exit 2
        }
        run_id=$2
        shift 2
        ;;
      --attempt)
        (($# >= 2)) || {
          printf 'error: --attempt requires a value\n' >&2
          exit 2
        }
        attempt=$2
        shift 2
        ;;
      *)
        printf 'error: unknown cache-key option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ $workload != canary && $workload != host-ci ]]; then
    printf 'error: --workload must be canary or host-ci\n' >&2
    exit 2
  fi
  if [[ ! $round =~ ^[1-9][0-9]*$ || ! $attempt =~ ^[1-9][0-9]*$ || -z $run_id ]]; then
    printf 'error: invalid round, run-id, or attempt\n' >&2
    exit 2
  fi

  collect_env
  local kache_ver="unknown"
  if command -v "$kache_bin_default" >/dev/null 2>&1; then
    kache_ver=$("$kache_bin_default" --version 2>/dev/null | sed -n '1p' | tr -cs 'A-Za-z0-9._-' '-' | sed 's/-$//')
    [[ -n $kache_ver ]] || kache_ver="unknown"
  fi

  printf 'frost-kache-exp-v1-%s-%s-%s-%s-%s-%s-%s-run%s-att%s-r%s\n' \
    "${source_revision:0:12}" \
    "$target_triple" \
    "$rustc_release" \
    "$kache_ver" \
    "${lock_sha:0:12}" \
    "${cfg_sha:0:12}" \
    "$workload" \
    "$run_id" \
    "$attempt" \
    "$round"
}

cmd_run_arm() {
  require_tool "$jq_bin"
  require_tool "$cargo_bin"
  local arm="" round="" workload="" out_path="" store_dir="" cache_key=""
  local cache_hit="" setup_ms=0 restore_ms=0 miss_lookup_ms=0 miss_lookup_status="" job_id="local"
  while (($# > 0)); do
    case $1 in
      --arm)
        (($# >= 2)) || {
          printf 'error: --arm requires a value\n' >&2
          exit 2
        }
        arm=$2
        shift 2
        ;;
      --round)
        (($# >= 2)) || {
          printf 'error: --round requires a value\n' >&2
          exit 2
        }
        round=$2
        shift 2
        ;;
      --workload)
        (($# >= 2)) || {
          printf 'error: --workload requires a value\n' >&2
          exit 2
        }
        workload=$2
        shift 2
        ;;
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --store-dir)
        (($# >= 2)) || {
          printf 'error: --store-dir requires a value\n' >&2
          exit 2
        }
        store_dir=$2
        shift 2
        ;;
      --cache-key)
        (($# >= 2)) || {
          printf 'error: --cache-key requires a value\n' >&2
          exit 2
        }
        cache_key=$2
        shift 2
        ;;
      --cache-hit)
        (($# >= 2)) || {
          printf 'error: --cache-hit requires a value\n' >&2
          exit 2
        }
        cache_hit=$2
        shift 2
        ;;
      --setup-ms)
        (($# >= 2)) || {
          printf 'error: --setup-ms requires a value\n' >&2
          exit 2
        }
        setup_ms=$2
        shift 2
        ;;
      --restore-ms)
        (($# >= 2)) || {
          printf 'error: --restore-ms requires a value\n' >&2
          exit 2
        }
        restore_ms=$2
        shift 2
        ;;
      --miss-lookup-ms)
        (($# >= 2)) || {
          printf 'error: --miss-lookup-ms requires a value\n' >&2
          exit 2
        }
        miss_lookup_ms=$2
        shift 2
        ;;
      --miss-lookup-status)
        (($# >= 2)) || {
          printf 'error: --miss-lookup-status requires a value\n' >&2
          exit 2
        }
        miss_lookup_status=$2
        shift 2
        ;;
      --job-id)
        (($# >= 2)) || {
          printf 'error: --job-id requires a value\n' >&2
          exit 2
        }
        job_id=$2
        shift 2
        ;;
      *)
        printf 'error: unknown run-arm option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done

  if [[ $arm != plain && $arm != cold && $arm != warm ]]; then
    printf 'error: --arm must be plain, cold, or warm\n' >&2
    exit 2
  fi
  if [[ $workload != canary && $workload != host-ci ]]; then
    printf 'error: --workload must be canary or host-ci\n' >&2
    exit 2
  fi
  if [[ ! $round =~ ^[1-9][0-9]*$ || -z $out_path ]]; then
    printf 'error: --round and --output are required\n' >&2
    exit 2
  fi
  if [[ ! $setup_ms =~ ^[0-9]+$ || ! $restore_ms =~ ^[0-9]+$ || ! $miss_lookup_ms =~ ^[0-9]+$ ]]; then
    printf 'error: timing overrides must be non-negative integers\n' >&2
    exit 2
  fi
  if [[ -n $miss_lookup_status && $miss_lookup_status != measured && $miss_lookup_status != failed && $miss_lookup_status != unexpected_hit && $miss_lookup_status != not_measured ]]; then
    printf 'error: invalid --miss-lookup-status: %s\n' "$miss_lookup_status" >&2
    exit 2
  fi
  if [[ $arm == cold && -z $miss_lookup_status ]]; then
    miss_lookup_status="not_measured"
  fi
  if [[ $arm != plain && -z $store_dir ]]; then
    printf 'error: --store-dir is required for cold and warm arms\n' >&2
    exit 2
  fi

  collect_env
  local kache_bin="" kache_ver="disabled"
  if [[ $arm != plain ]]; then
    if ! kache_bin=$(command -v "$kache_bin_default" 2>/dev/null); then
      printf 'error: kache not found for %s arm\n' "$arm" >&2
      exit 1
    fi
    kache_ver=$("$kache_bin" --version 2>/dev/null | sed -n '1p' || printf 'kache unknown')
  fi

  arm_scratch_dir=$(mktemp -d "${TMPDIR:-/tmp}/frost-kache-arm.XXXXXXXX")
  cleanup_arm() {
    local rc=$?
    if [[ -n ${arm_scratch_dir:-} && -d $arm_scratch_dir ]]; then
      rm -rf -- "$arm_scratch_dir"
    fi
    return "$rc"
  }
  trap cleanup_arm EXIT

  local target_dir="$arm_scratch_dir/cargo-target"
  local runtime_dir="$arm_scratch_dir/kache-runtime"
  mkdir -p "$target_dir" "$runtime_dir"
  if [[ $arm != plain ]]; then
    mkdir -p "$store_dir"
  fi

  local status="valid" reason_json="null"
  local symbolic_argv='["cargo","build","--offline","--locked","--lib","-p","frost-collections","--features","int-set"]'
  if [[ $workload == host-ci ]]; then
    symbolic_argv='["make","check","&&","make","profiles","&&","make","examples"]'
  fi

  local build_rc=0 flush_rc=0 build_ms=0 flush_ms=0 misses=0 local_hits=0 total_events=0
  if [[ $arm == warm && $cache_hit != true ]]; then
    status="invalid"
    reason_json='"cache_restore_miss"'
    build_rc=4
  elif [[ $arm == cold && $miss_lookup_status == unexpected_hit ]]; then
    status="invalid"
    reason_json='"unexpected_cold_cache_hit"'
    build_rc=4
  elif [[ $arm == cold && $miss_lookup_status == failed ]]; then
    status="invalid"
    reason_json='"cold_miss_lookup_failed"'
    build_rc=4
  else
    local start_ms=0 end_ms=0
    start_ms=$(now_ms)
    if (
      cd "$root" || exit 1
      export CARGO_INCREMENTAL=0
      export CARGO_TARGET_DIR="$target_dir"
      export CARGO_BUILD_BUILD_DIR="$target_dir"
      export RUSTC_WORKSPACE_WRAPPER=""
      export CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER=""
      if [[ $arm == plain ]]; then
        export RUSTC_WRAPPER=""
        export KACHE_DISABLED=1
      else
        for var in "${!KACHE_@}"; do
          unset "$var"
        done
        export KACHE_CONFIG="$root/.config/kache.toml"
        export KACHE_HOST_CONFIG=""
        export KACHE_LOCAL_ONLY=1
        export KACHE_CACHE_DIR="$store_dir"
        export KACHE_RUNTIME_DIR="$runtime_dir"
        export KACHE_LOG_FILE_PATH="$runtime_dir/kache.log"
        export RUSTC_WRAPPER="$kache_bin"
      fi
      if [[ $workload == canary ]]; then
        "$cargo_bin" build --offline --locked --lib -p frost-collections --features int-set
      else
        "$make_bin" check \
          && "$make_bin" profiles \
          && "$make_bin" examples
      fi
    ); then
      build_rc=0
    else
      build_rc=$?
    fi
    end_ms=$(now_ms)
    build_ms=$((end_ms - start_ms))
    if ((build_ms < 0)); then build_ms=0; fi

    if [[ $arm != plain ]]; then
      local f_start=0 f_end=0
      f_start=$(now_ms)
      if KACHE_CONFIG="$root/.config/kache.toml" KACHE_HOST_CONFIG="" KACHE_LOCAL_ONLY=1 \
        KACHE_CACHE_DIR="$store_dir" KACHE_RUNTIME_DIR="$runtime_dir" \
        "$kache_bin" daemon stop >/dev/null 2>"$runtime_dir/daemon-stop.stderr"; then
        flush_rc=0
      else
        flush_rc=$?
      fi
      f_end=$(now_ms)
      flush_ms=$((f_end - f_start))
      if ((flush_ms < 0)); then flush_ms=0; fi
    fi

    if ((build_rc != 0)); then
      status="invalid"
      reason_json='"workload_command_failed"'
    elif [[ $arm != plain ]] && ((flush_rc != 0)); then
      status="invalid"
      reason_json='"daemon_flush_failed"'
    elif [[ $arm != plain ]]; then
      local events_file="$runtime_dir/events.jsonl"
      if [[ ! -s $events_file ]]; then
        status="invalid"
        reason_json='"missing_compiler_events"'
      else
        local stats_json=""
        if ! stats_json=$("$jq_bin" -s '
          {
            total: length,
            miss: ([.[] | select(.result == "miss")] | length),
            local_hit: ([.[] | select(.result == "local_hit")] | length)
          }
        ' "$events_file"); then
          status="invalid"
          reason_json='"malformed_compiler_events"'
        else
          total_events=$(printf '%s\n' "$stats_json" | "$jq_bin" -r '.total')
          misses=$(printf '%s\n' "$stats_json" | "$jq_bin" -r '.miss')
          local_hits=$(printf '%s\n' "$stats_json" | "$jq_bin" -r '.local_hit')
          if [[ $arm == cold ]] && ((misses <= 0)); then
            status="invalid"
            reason_json='"zero_cold_misses"'
          elif [[ $arm == warm ]] && ((local_hits <= 0)); then
            status="invalid"
            reason_json='"zero_warm_local_hits"'
          fi
        fi
      fi
    fi
  fi

  local store_bytes=0
  if [[ $arm != plain ]]; then
    store_bytes=$(dir_bytes "$store_dir")
  fi

  local cache_hit_json="null"
  if [[ $arm == warm ]]; then
    if [[ $cache_hit == true ]]; then
      cache_hit_json="true"
    else
      cache_hit_json="false"
    fi
  fi

  local miss_lookup_status_json="null"
  if [[ $arm == cold ]]; then
    miss_lookup_status_json=$(printf '%s' "$miss_lookup_status" | "$jq_bin" -R .)
  fi
  local flush_status_json="null"
  if [[ $arm != plain ]]; then
    if ((flush_rc == 0)); then
      flush_status_json='"success"'
    else
      flush_status_json='"failed"'
    fi
  fi

  mkdir -p "$(dirname "$out_path")"
  # shellcheck disable=SC2016
  "$jq_bin" -n \
    --arg schema "frost-kache-ci-arm/v1" \
    --arg arm "$arm" \
    --argjson round "$round" \
    --arg workload "$workload" \
    --arg status "$status" \
    --argjson reason "$reason_json" \
    --arg rev "$source_revision" \
    --argjson dirty "$source_dirty" \
    --arg observed_at "$observed_at" \
    --arg target "$target_triple" \
    --arg rustc_release "$rustc_release" \
    --arg cargo_ver "$cargo_version" \
    --arg kache_ver "$kache_ver" \
    --arg lock_sha "$lock_sha" \
    --arg cfg_sha "$cfg_sha" \
    --argjson argv "$symbolic_argv" \
    --arg cache_key "$cache_key" \
    --argjson cache_hit "$cache_hit_json" \
    --argjson miss_lookup_status "$miss_lookup_status_json" \
    --argjson flush_status "$flush_status_json" \
    --arg job_id "$job_id" \
    --argjson setup_ms "$setup_ms" \
    --argjson restore_ms "$restore_ms" \
    --argjson miss_lookup_ms "$miss_lookup_ms" \
    --argjson build_ms "$build_ms" \
    --argjson flush_ms "$flush_ms" \
    --argjson build_rc "$build_rc" \
    --argjson flush_rc "$flush_rc" \
    --argjson misses "$misses" \
    --argjson local_hits "$local_hits" \
    --argjson total_events "$total_events" \
    --argjson store_bytes "$store_bytes" \
    '{
      schema: $schema,
      arm: $arm,
      round: $round,
      workload: $workload,
      status: $status,
      reason: $reason,
      source_revision: $rev,
      source_dirty: $dirty,
      observed_at: $observed_at,
      target: $target,
      rustc_release: $rustc_release,
      cargo_version: $cargo_ver,
      kache_version: $kache_ver,
      lockfile_sha256: $lock_sha,
      kache_config_sha256: $cfg_sha,
      sanitized_argv: $argv,
      cache_key: (if $cache_key == "" then null else $cache_key end),
      restored_key_exact_hit: $cache_hit,
      miss_lookup_status: $miss_lookup_status,
      flush_status: $flush_status,
      flush_exit_code: (if $arm == "plain" then null else $flush_rc end),
      save_status: (if $arm == "cold" then "pending" else null end),
      job_id: $job_id,
      timing_resolution: "milliseconds",
      durations_ms: {
        setup: $setup_ms,
        restore: $restore_ms,
        miss_lookup: $miss_lookup_ms,
        build: $build_ms,
        flush: $flush_ms,
        save: 0
      },
      process_exit_code: $build_rc,
      kache_events: {
        total: $total_events,
        cold_misses: $misses,
        warm_local_hits: $local_hits
      },
      store_bytes: $store_bytes,
      service_bytes: null,
      service_bytes_status: (if $arm == "cold" then "pending" else null end)
    }' >"$out_path"

  if [[ $status != valid ]]; then
    printf 'error: %s arm round %s invalid (%s)\n' "$arm" "$round" "$reason_json" >&2
    return 4
  fi
  return 0
}

cmd_finalize_cold() {
  require_tool "$jq_bin"
  local in_path="" out_path="" save_ms=0 save_status="" service_bytes="null" service_bytes_status=""
  while (($# > 0)); do
    case $1 in
      --input)
        (($# >= 2)) || {
          printf 'error: --input requires a value\n' >&2
          exit 2
        }
        in_path=$2
        shift 2
        ;;
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --save-ms)
        (($# >= 2)) || {
          printf 'error: --save-ms requires a value\n' >&2
          exit 2
        }
        save_ms=$2
        shift 2
        ;;
      --save-status)
        (($# >= 2)) || {
          printf 'error: --save-status requires a value\n' >&2
          exit 2
        }
        save_status=$2
        shift 2
        ;;
      --service-bytes)
        (($# >= 2)) || {
          printf 'error: --service-bytes requires a value\n' >&2
          exit 2
        }
        service_bytes=$2
        shift 2
        ;;
      --service-bytes-status)
        (($# >= 2)) || {
          printf 'error: --service-bytes-status requires a value\n' >&2
          exit 2
        }
        service_bytes_status=$2
        shift 2
        ;;
      *)
        printf 'error: unknown finalize-cold option: %s\n' "$1" >&2
        exit 2
        ;;
    esac
  done
  if [[ ! -f $in_path || -z $out_path ]]; then
    printf 'error: finalize-cold requires existing --input and --output\n' >&2
    exit 2
  fi
  if [[ ! $save_ms =~ ^[0-9]+$ ]]; then
    printf 'error: --save-ms must be a non-negative integer\n' >&2
    exit 2
  fi
  if [[ -z $service_bytes_status ]]; then
    if [[ $service_bytes == null ]]; then
      service_bytes_status="unavailable"
    elif [[ $service_bytes =~ ^[1-9][0-9]*$ ]]; then
      service_bytes_status="measured"
    else
      printf 'error: --service-bytes must be a positive integer or null (got: %s)\n' "$service_bytes" >&2
      exit 2
    fi
  fi
  if [[ $service_bytes_status == unavailable ]]; then
    if [[ $service_bytes != null ]]; then
      printf 'error: --service-bytes-status=unavailable requires --service-bytes null\n' >&2
      exit 2
    fi
  elif [[ $service_bytes_status == measured ]]; then
    if [[ ! $service_bytes =~ ^[1-9][0-9]*$ ]]; then
      printf 'error: --service-bytes-status=measured requires a positive integer --service-bytes\n' >&2
      exit 2
    fi
  else
    printf 'error: --service-bytes-status must be measured or unavailable (got: %s)\n' "$service_bytes_status" >&2
    exit 2
  fi
  mkdir -p "$(dirname "$out_path")"
  # shellcheck disable=SC2016
  "$jq_bin" \
    --argjson save_ms "$save_ms" \
    --arg save_status "$save_status" \
    --argjson service_bytes "$service_bytes" \
    --arg service_bytes_status "$service_bytes_status" '
    .durations_ms.save = $save_ms
    | .save_status = $save_status
    | .service_bytes = $service_bytes
    | .service_bytes_status = $service_bytes_status
    | .cache_event_status = {
        miss_lookup: (.miss_lookup_status // "not_measured"),
        flush: (.flush_status // "unknown"),
        save: $save_status,
        service_lookup: $service_bytes_status
      }
    | if ($save_status != "success") and (.status == "valid") then
        .status = "invalid" | .reason = "cache_save_failed"
      else . end
  ' "$in_path" >"$out_path"
}

cmd_evaluate() {
  require_tool "$jq_bin"
  local out_path="" hit_rate="0.80" min_rounds=5
  local inputs=()
  while (($# > 0)); do
    case $1 in
      --output)
        (($# >= 2)) || {
          printf 'error: --output requires a value\n' >&2
          exit 2
        }
        out_path=$2
        shift 2
        ;;
      --assumed-hit-rate)
        (($# >= 2)) || {
          printf 'error: --assumed-hit-rate requires a value\n' >&2
          exit 2
        }
        hit_rate=$2
        shift 2
        ;;
      --min-rounds)
        (($# >= 2)) || {
          printf 'error: --min-rounds requires a value\n' >&2
          exit 2
        }
        min_rounds=$2
        shift 2
        ;;
      -*)
        printf 'error: unknown evaluate option: %s\n' "$1" >&2
        exit 2
        ;;
      *)
        inputs+=("$1")
        shift
        ;;
    esac
  done

  if [[ -z $out_path || ${#inputs[@]} -eq 0 ]]; then
    printf 'error: evaluate requires --output and one or more arm receipt JSON files\n' >&2
    exit 2
  fi
  if [[ ! $min_rounds =~ ^[1-9][0-9]*$ ]]; then
    printf 'error: --min-rounds must be a positive integer\n' >&2
    exit 2
  fi

  local f=""
  for f in "${inputs[@]}"; do
    if [[ ! -f $f ]]; then
      printf 'error: arm receipt missing: %s\n' "$f" >&2
      exit 2
    fi
  done

  local now_utc=""
  now_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')

  local eval_json=""
  # shellcheck disable=SC2016
  if ! eval_json=$("$jq_bin" -s -e \
    --argjson h "$hit_rate" \
    --argjson min_rounds "$min_rounds" \
    --arg now_utc "$now_utc" '
    def median:
      sort as $s | ($s | length) as $n |
      if $n == 0 then null
      elif ($n % 2) == 1 then $s[($n - 1) / 2]
      else ($s[($n / 2) - 1] + $s[$n / 2]) / 2 end;
    if (($h | type) != "number") or ($h <= 0) or ($h > 1) then
      error("assumed_hit_rate must be in (0, 1]")
    elif any(.[]; .schema != "frost-kache-ci-arm/v1") then
      error("all inputs must use schema frost-kache-ci-arm/v1")
    elif any(.[]; .status != "valid") then
      error("one or more experiment arms are invalid")
    elif (([ .[].source_revision ] | unique | length) != 1)
      or (([ .[].target ] | unique | length) != 1)
      or (([ .[].workload ] | unique | length) != 1) then
      error("arm receipts disagree on source_revision, target, or workload")
    else
      (group_by(.round) | map(
        (map(select(.arm == "plain"))) as $p |
        (map(select(.arm == "cold"))) as $c |
        (map(select(.arm == "warm"))) as $w |
        if (($p | length) != 1) or (($c | length) != 1) or (($w | length) != 1) then
          error("round " + (.[0].round | tostring) + " is missing plain, cold, or warm arm")
        elif ($c[0].save_status != "success") then
          error("round " + (.[0].round | tostring) + " cold cache save did not succeed")
        elif ($c[0].flush_status == "failed") or ($w[0].flush_status == "failed") then
          error("round " + (.[0].round | tostring) + " daemon flush failed")
        elif ($w[0].restored_key_exact_hit != true) then
          error("round " + (.[0].round | tostring) + " warm arm lacked exact restored key hit")
        elif ($c[0].cache_key != $w[0].cache_key) then
          error("round " + (.[0].round | tostring) + " cold and warm cache keys do not match")
        else
          ($p[0].durations_ms.build / 1000) as $P |
          (($w[0].durations_ms.setup + $w[0].durations_ms.restore + $w[0].durations_ms.build + $w[0].durations_ms.flush) / 1000) as $W |
          (($c[0].durations_ms.miss_lookup // 0) / 1000) as $miss_lookup_s |
          (($c[0].durations_ms.setup + ($c[0].durations_ms.miss_lookup // 0) + $c[0].durations_ms.build + $c[0].durations_ms.flush + $c[0].durations_ms.save) / 1000) as $M |
          ($h * $W + (1 - $h) * $M) as $E |
          ($c[0].service_bytes_status // "unavailable") as $sb_status |
          ($c[0].miss_lookup_status // "not_measured") as $ml_status |
          {
            round: .[0].round,
            cache_key: $c[0].cache_key,
            plain_secs: $P,
            warm_total_secs: $W,
            miss_lookup_secs: $miss_lookup_s,
            miss_lookup_status: $ml_status,
            miss_total_secs: $M,
            expected_cached_secs: $E,
            net_savings_secs: ($P - $E),
            cold_misses: $c[0].kache_events.cold_misses,
            warm_local_hits: $w[0].kache_events.warm_local_hits,
            store_bytes: $c[0].store_bytes,
            service_bytes: $c[0].service_bytes,
            service_bytes_status: $sb_status,
            job_ids: {
              plain: $p[0].job_id,
              cold: $c[0].job_id,
              warm: $w[0].job_id
            }
          }
        end
      )) as $pairs |
      if ($pairs | length) < $min_rounds then
        error("insufficient paired rounds: got " + ($pairs | length | tostring) + ", require >= " + ($min_rounds | tostring))
      else
        ($pairs | map(.plain_secs) | median) as $med_p |
        ($pairs | map(.warm_total_secs) | median) as $med_w |
        ($pairs | map(.miss_total_secs) | median) as $med_m |
        ($pairs | map(.expected_cached_secs) | median) as $med_e |
        ($pairs | map(.net_savings_secs) | median) as $med_s |
        ($pairs | map(.net_savings_secs) | min) as $min_s |
        ($pairs | all(.service_bytes_status == "measured" and (.service_bytes | type) == "number" and .service_bytes > 0)) as $sb_ok |
        ($pairs | all(.miss_lookup_status == "measured")) as $ml_ok |
        ($sb_ok and $ml_ok) as $transfer_ok |
        (if ($med_p * 0.05) > 2.0 then ($med_p * 0.05) else 2.0 end) as $threshold_s |
        (if $med_w >= $med_p then null
         elif $med_m == $med_w then 0.0
         else (($med_m - $med_p) / ($med_m - $med_w)) end) as $breakeven_h |
        (
          (if ($sb_ok | not) then ["unavailable_service_bytes"] else [] end)
          + (if ($ml_ok | not) then ["unmeasured_miss_lookup"] else [] end)
          + (if ($med_e >= $med_p) then ["expected_time_not_faster"] else [] end)
          + (if ($med_s < $threshold_s) then ["savings_below_threshold"] else [] end)
          + (if ($min_s <= 0) then ["non_positive_min_savings"] else [] end)
        ) as $blockers |
        (($med_e < $med_p) and ($med_s >= $threshold_s) and ($min_s > 0) and $transfer_ok) as $passes |
        (.[0]) as $first |
        {
          schema: "frost-kache-ci-observation/v1",
          observed_at: $now_utc,
          source_revision: $first.source_revision,
          source_dirty: (any(.[]; .source_dirty == true)),
          target: $first.target,
          workload: $first.workload,
          rustc_release: $first.rustc_release,
          cargo_version: $first.cargo_version,
          lockfile_sha256: $first.lockfile_sha256,
          kache_config_sha256: $first.kache_config_sha256,
          ci_yml_untouched: true,
          decision_rule: {
            formula: "h*W + (1 - h)*M < P",
            assumed_hit_rate: $h,
            min_rounds_required: $min_rounds,
            observed_rounds: ($pairs | length),
            min_savings_threshold_secs: $threshold_s,
            break_even_hit_rate: $breakeven_h
          },
          summary: {
            median_plain_secs: $med_p,
            median_warm_total_secs: $med_w,
            median_miss_total_secs: $med_m,
            median_expected_cached_secs: $med_e,
            median_net_savings_secs: $med_s,
            min_paired_net_savings_secs: $min_s,
            transfer_evidence_complete: $transfer_ok,
            promotion_blockers: $blockers,
            meets_rollout_threshold: $passes,
            recommendation: (if $passes then "eligible_for_ci_review" else "do_not_enable_ci" end)
          },
          paired_rounds: $pairs
        }
      end
    end
  ' "${inputs[@]}"); then
    exit 4
  fi

  mkdir -p "$(dirname "$out_path")"
  printf '%s\n' "$eval_json" >"$out_path"
  return 0
}

if (($# < 1)); then
  usage
  exit 2
fi

subcmd=$1
shift
case $subcmd in
  cache-key) cmd_cache_key "$@" ;;
  run-arm) cmd_run_arm "$@" ;;
  finalize-cold) cmd_finalize_cold "$@" ;;
  evaluate) cmd_evaluate "$@" ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    printf 'error: unknown subcommand: %s\n' "$subcmd" >&2
    usage
    exit 2
    ;;
esac
