#!/usr/bin/env bash
# Executable, Bash 3.2+; jq, BSD/GNU find (-print0), awk, mktemp, and rm on macOS/Linux.
# Validates documentation authority metadata against docs/maintainers/rules.json:
#   1. Strict rules.json schema and canonical owner/template/index path existence.
#   2. @spec:<capability> references under openspec/ resolve to spec.md files.
#   3. Active docs exclude stale pre-Layout F1a crate names and dead docs/reviews/ refs.
#   4. Maintained docs under docs/ and crates/*/docs/ are indexed in configured READMEs
#      (ignoring fenced code blocks and HTML comments inside index files).
#   5. YAML front matter kind/status/owner_crate enums, YYYY-MM-DD dates,
#      superseded_by repo-file resolution, duplicate-key & plain-scalar checks,
#      required keys, unique IDs, and per-pattern mandatory enforce_roots.
set -euo pipefail
export LC_ALL=C

if ((BASH_VERSINFO[0] < 3 || (BASH_VERSINFO[0] == 3 && BASH_VERSINFO[1] < 2))); then
  printf 'Bash 3.2 or newer is required.\n' >&2
  exit 2
fi
if (($# > 1)) || [[ ${1:-} == -* ]]; then
  printf 'Usage: %s [project-root]\n' "$0" >&2
  exit 2
fi

jq_bin=${JQ:-jq}
if ! command -v "$jq_bin" >/dev/null 2>&1; then
  printf 'error: %s is required to run %s\n' "$jq_bin" "$0" >&2
  exit 2
fi

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P) || exit 1
root=$(cd -- "${1:-$script_dir/..}" && pwd -P) || exit 1
readonly root
rules_file="$root/docs/maintainers/rules.json"
if [[ ! -f $rules_file || ! -r $rules_file ]]; then
  printf 'error: missing rules registry: docs/maintainers/rules.json\n' >&2
  exit 1
fi

temporary=$(mktemp -d "${TMPDIR:-/tmp}/frost-doc-meta.XXXXXX") || exit 1
readonly temporary
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Fail-closed validation of rules.json structure and non-empty doc_authority rules.
if ! "$jq_bin" -e '
  def non_empty_str: type == "string" and length > 0;
  def non_empty_str_array: type == "array" and length > 0 and all(.[]; non_empty_str);
  def str_array: type == "array" and all(.[]; non_empty_str);

  .schema == "frost-maintainer-rule-links/v1"
  and (.doc_authority | type == "object")
  and .doc_authority.schema == "frost-doc-authority/v1"
  and (.doc_authority.sources_of_truth | type == "array" and length > 0 and all(.[];
    type == "object"
    and (.canonical | non_empty_str)
    and ((has("companions") | not) or (.companions | str_array))
  ))
  and (.doc_authority.openspec | type == "object")
  and (.doc_authority.openspec.scan_root | non_empty_str)
  and (.doc_authority.openspec.spec_roots | non_empty_str_array)
  and (.doc_authority.indexing | type == "object")
  and (.doc_authority.indexing.index_files | non_empty_str_array)
  and (.doc_authority.indexing.required_roots | non_empty_str_array)
  and (.doc_authority.indexing.exclude_basenames | str_array)
  and ((.doc_authority.indexing | has("symlink_aliases") | not)
    or (.doc_authority.indexing.symlink_aliases | type == "array" and all(.[];
      type == "object"
      and (.link_path | non_empty_str)
      and (.target_path | non_empty_str)
    )))
  and (.doc_authority.forbidden_patterns | type == "object")
  and (.doc_authority.forbidden_patterns.stale_pre_f1a_crates | non_empty_str_array)
  and (.doc_authority.forbidden_patterns.dead_review_paths | non_empty_str_array)
  and (.doc_authority.forbidden_patterns.scan_roots | non_empty_str_array)
  and ((.doc_authority.forbidden_patterns | has("historical_allowlist_prefixes") | not)
    or (.doc_authority.forbidden_patterns.historical_allowlist_prefixes | str_array))
  and (.doc_authority.front_matter | type == "object")
  and (.doc_authority.front_matter.required_keys | non_empty_str_array)
  and (.doc_authority.front_matter.kinds | non_empty_str_array)
  and (.doc_authority.front_matter.statuses | non_empty_str_array)
  and ((.doc_authority.front_matter | has("enforce_roots") | not)
    or (.doc_authority.front_matter.enforce_roots | non_empty_str_array))
  and ((.doc_authority.front_matter | has("allowed_owner_crates") | not)
    or (.doc_authority.front_matter.allowed_owner_crates | non_empty_str_array))
  and ((.doc_authority.front_matter | has("exclude_basenames") | not)
    or (.doc_authority.front_matter.exclude_basenames | str_array))
  and ((.doc_authority.front_matter | has("exclude_prefixes") | not)
    or (.doc_authority.front_matter.exclude_prefixes | str_array))
' "$rules_file" >/dev/null 2>&1; then
  printf 'error: invalid or incomplete doc_authority schema in docs/maintainers/rules.json\n' >&2
  exit 1
fi

errors=0

# Expand a repo-relative directory pattern (supporting one "*" path segment).
expanded_dirs=()
expand_root_dirs() {
  local pattern=$1 saved_nullglob=0 prefix suffix entry
  if shopt -q nullglob; then
    saved_nullglob=1
  else
    shopt -s nullglob
  fi
  expanded_dirs=()
  if [[ $pattern == *'*'* ]]; then
    prefix=${pattern%%\**}
    suffix=${pattern#*\*}
    for entry in "$root/$prefix"*; do
      if [[ -d "$entry$suffix" ]]; then
        expanded_dirs+=("$entry$suffix")
      fi
    done
  elif [[ -d "$root/$pattern" ]]; then
    expanded_dirs+=("$root/$pattern")
  fi
  if ((saved_nullglob == 0)); then
    shopt -u nullglob
  fi
}

# Decode URL percent-escapes into decoded; reject encoded NUL (%00).
decoded=
decode_path() {
  local remaining=$1 byte hex prefix
  decoded=
  while [[ $remaining == *%* ]]; do
    prefix=${remaining%%\%*}
    decoded+=$prefix
    remaining=${remaining#*%}
    hex=${remaining:0:2}
    if [[ $hex =~ ^[[:xdigit:]]{2}$ ]]; then
      if [[ $hex == 00 ]]; then
        return 1
      fi
      printf -v byte '%b' "\\x$hex"
      decoded+=$byte
      remaining=${remaining:2}
    else
      decoded+=%
    fi
  done
  decoded+=$remaining
}

# Resolve a repo-relative path physically inside $root as a regular file,
# setting resolved_repo_path to its canonical repo-relative path.
resolved_repo_path=
resolve_repo_file_path() {
  local rel_target=$1
  local full="$root/$rel_target"
  resolved_repo_path=
  if [[ ! -f $full ]]; then
    return 1
  fi
  local cur=$full hops=0 parent base phys_parent ltarget
  while :; do
    if [[ $cur == */* ]]; then
      parent=${cur%/*}
      base=${cur##*/}
      [[ -z $parent ]] && parent=/
    else
      parent=.
      base=$cur
    fi
    phys_parent=$(cd -- "$parent" 2>/dev/null && pwd -P) || return 1
    cur="$phys_parent/$base"
    if [[ ! -L $cur ]]; then
      break
    fi
    hops=$((hops + 1))
    if ((hops > 40)); then
      return 1
    fi
    ltarget=$(readlink "$cur") || return 1
    if [[ $ltarget == /* ]]; then
      cur=$ltarget
    else
      cur="$phys_parent/$ltarget"
    fi
  done
  if [[ ! -f $cur ]]; then
    return 1
  fi
  if [[ $phys_parent != "$root" && $phys_parent != "$root/"* ]]; then
    return 1
  fi
  resolved_repo_path=${cur#"$root"/}
  return 0
}

# Verify a repo-relative file path resolves physically inside $root as a regular file.
check_repo_file_exists() {
  resolve_repo_file_path "$1"
}

# 1. Verify all paths declared in rules.json exist.
"$jq_bin" -r '
  [
    (.entry.path // empty),
    (.entry.target // empty),
    ((.authority // [])[] | .path),
    ((.companions // [])[]),
    ((.doc_authority.sources_of_truth // [])[] | .canonical, ((.companions // [])[])),
    (.doc_authority.templates.adr // empty),
    (.doc_authority.templates.proposal // empty),
    (.doc_authority.templates.research_dir // empty),
    ((.doc_authority.indexing.index_files // [])[])
  ] | unique[]
' "$rules_file" >"$temporary/declared-paths"

declared_checked=0
while IFS= read -r rel_path || [[ -n $rel_path ]]; do
  rel_path=${rel_path%$'\r'}
  [[ -z $rel_path ]] && continue
  declared_checked=$((declared_checked + 1))
  trimmed_path=${rel_path%/}
  if [[ ! -e "$root/$trimmed_path" ]]; then
    printf 'docs/maintainers/rules.json: missing declared path %s\n' "$rel_path" >&2
    errors=$((errors + 1))
  fi
done <"$temporary/declared-paths"

# 2. Verify @spec:<capability> references under openspec/ resolve to spec.md files.
openspec_scan_root=$("$jq_bin" -r '.doc_authority.openspec.scan_root' "$rules_file")
openspec_scan_root=${openspec_scan_root%$'\r'}
"$jq_bin" -r '.doc_authority.openspec.spec_roots[]' "$rules_file" >"$temporary/spec-roots"

: >"$temporary/known-specs"
while IFS= read -r spec_root_pat || [[ -n $spec_root_pat ]]; do
  spec_root_pat=${spec_root_pat%$'\r'}
  [[ -z $spec_root_pat ]] && continue
  expand_root_dirs "$spec_root_pat"
  if ((${#expanded_dirs[@]} > 0)); then
    for sdir in "${expanded_dirs[@]}"; do
      saved_ng=0
      if shopt -q nullglob; then
        saved_ng=1
      else
        shopt -s nullglob
      fi
      for spec_file in "$sdir"/*/spec.md; do
        if [[ -f $spec_file ]]; then
          cap_dir=${spec_file%/spec.md}
          cap_name=${cap_dir##*/}
          printf '%s\n' "$cap_name" >>"$temporary/known-specs"
        fi
      done
      if ((saved_ng == 0)); then
        shopt -u nullglob
      fi
    done
  fi
done <"$temporary/spec-roots"

spec_refs_checked=0
if [[ ! -d "$root/$openspec_scan_root" ]]; then
  printf 'docs/maintainers/rules.json: openspec.scan_root directory does not exist: %s\n' "$openspec_scan_root" >&2
  errors=$((errors + 1))
else
  if [[ ! -s $temporary/known-specs ]]; then
    printf 'docs/maintainers/rules.json: no capability spec.md files discovered under openspec.spec_roots\n' >&2
    errors=$((errors + 1))
  fi
  find "$root/$openspec_scan_root" -type d -name supplied -prune -o \
    \( -type f -o -type l \) -name '*.md' -print0 >"$temporary/openspec-files"
  openspec_files=()
  while IFS= read -r -d '' f; do
    openspec_files+=("$f")
  done <"$temporary/openspec-files"
  if ((${#openspec_files[@]} == 0)); then
    printf 'docs/maintainers/rules.json: openspec.scan_root "%s" matched no markdown files\n' "$openspec_scan_root" >&2
    errors=$((errors + 1))
  else
    awk -v root_prefix="$root/" -v specs_file="$temporary/known-specs" '
      BEGIN {
        while ((rc = (getline cap < specs_file)) > 0) {
          sub(/\r$/, "", cap)
          if (cap != "") known[cap] = 1
        }
        close(specs_file)
        checked = 0
        errs = 0
        for (fi = 1; fi < ARGC; fi++) {
          fname = ARGV[fi]
          ARGV[fi] = ""
          rel = fname
          if (index(rel, root_prefix) == 1) {
            rel = substr(rel, length(root_prefix) + 1)
          }
          line_no = 0
          while ((rc = (getline line < fname)) > 0) {
            line_no++
            sub(/\r$/, "", line)
            rest = line
            while (match(rest, /@spec:[a-z0-9][a-z0-9-]*/)) {
              token = substr(rest, RSTART, RLENGTH)
              cap = substr(token, 7)
              rest = substr(rest, RSTART + RLENGTH)
              checked++
              if (!(cap in known)) {
                printf "%s:%d: unresolved %s\n", rel, line_no, token > "/dev/stderr"
                errs++
              }
            }
          }
          if (rc < 0) exit 2
          close(fname)
        }
        printf "%d %d\n", checked, errs
        exit 0
      }
    ' "${openspec_files[@]}" >"$temporary/spec-result"
    read -r spec_refs_checked spec_errs <"$temporary/spec-result"
    errors=$((errors + spec_errs))
  fi
fi

# 3. Verify active docs contain zero forbidden stale crate names or dead docs/reviews/ refs.
"$jq_bin" -r '
  (.doc_authority.forbidden_patterns.stale_pre_f1a_crates
   + .doc_authority.forbidden_patterns.dead_review_paths)[]
' "$rules_file" >"$temporary/forbidden-patterns"

allow_paths=()
while IFS= read -r line || [[ -n $line ]]; do
  line=${line%$'\r'}
  [[ -n $line ]] && allow_paths+=("$line")
done < <("$jq_bin" -r '(.doc_authority.forbidden_patterns.historical_allowlist_paths // [])[]' "$rules_file")

allow_prefixes=()
while IFS= read -r line || [[ -n $line ]]; do
  line=${line%$'\r'}
  [[ -n $line ]] && allow_prefixes+=("$line")
done < <("$jq_bin" -r '(.doc_authority.forbidden_patterns.historical_allowlist_prefixes // [])[]' "$rules_file")

# Validate every literal historical_allowlist_prefixes entry resolves inside $root
# to an existing file or a directory with at least one existing descendant.
if ((${#allow_prefixes[@]} > 0)); then
  for allow_pref in "${allow_prefixes[@]}"; do
    if [[ $allow_pref == /* || $allow_pref == .. || $allow_pref == */.. || $allow_pref == ../* || $allow_pref == */../* ]]; then
      printf 'docs/maintainers/rules.json: invalid historical_allowlist_prefixes entry: %s\n' "$allow_pref" >&2
      errors=$((errors + 1))
      continue
    fi
    pref_trimmed=${allow_pref%/}
    if [[ -d "$root/$pref_trimmed" ]]; then
      if ! pref_phys=$(cd -- "$root/$pref_trimmed" 2>/dev/null && pwd -P) \
        || [[ $pref_phys != "$root" && $pref_phys != "$root/"* ]]; then
        printf 'docs/maintainers/rules.json: historical_allowlist_prefixes entry escapes repository root: %s\n' "$allow_pref" >&2
        errors=$((errors + 1))
        continue
      fi
      : >"$temporary/allow-prefix-hits"
      find "$root/$pref_trimmed" -type d \( -name supplied -o -name target \) -prune -o \
        \( -type f -o -type l \) -print0 >"$temporary/allow-prefix-hits"
      if [[ ! -s "$temporary/allow-prefix-hits" ]]; then
        printf 'docs/maintainers/rules.json: historical_allowlist_prefixes entry has no existing descendants: %s\n' "$allow_pref" >&2
        errors=$((errors + 1))
      fi
    elif [[ $allow_pref != */ ]] && resolve_repo_file_path "$pref_trimmed"; then
      :
    else
      printf 'docs/maintainers/rules.json: historical_allowlist_prefixes entry does not exist: %s\n' "$allow_pref" >&2
      errors=$((errors + 1))
    fi
  done
fi

allow_basenames=()
while IFS= read -r line || [[ -n $line ]]; do
  line=${line%$'\r'}
  [[ -n $line ]] && allow_basenames+=("$line")
done < <("$jq_bin" -r '(.doc_authority.forbidden_patterns.historical_allowlist_basenames // [])[]' "$rules_file")

is_allowlisted_historical() {
  local rel=$1 base=${1##*/} item
  if ((${#allow_paths[@]} > 0)); then
    for item in "${allow_paths[@]}"; do
      if [[ $rel == "$item" ]]; then
        return 0
      fi
    done
  fi
  if ((${#allow_prefixes[@]} > 0)); then
    for item in "${allow_prefixes[@]}"; do
      if [[ $rel == "$item"* ]]; then
        return 0
      fi
    done
  fi
  if ((${#allow_basenames[@]} > 0)); then
    for item in "${allow_basenames[@]}"; do
      if [[ $base == "$item" ]]; then
        return 0
      fi
    done
  fi
  return 1
}

: >"$temporary/active-scan-files"
matched_scan_dirs=0
while IFS= read -r scan_root_pat || [[ -n $scan_root_pat ]]; do
  scan_root_pat=${scan_root_pat%$'\r'}
  [[ -z $scan_root_pat ]] && continue
  expand_root_dirs "$scan_root_pat"
  if ((${#expanded_dirs[@]} > 0)); then
    matched_scan_dirs=$((matched_scan_dirs + ${#expanded_dirs[@]}))
    for sdir in "${expanded_dirs[@]}"; do
      find "$sdir" -type d \( -name supplied -o -name target \) -prune -o \
        \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/active-scan-files"
    done
  fi
done < <("$jq_bin" -r '.doc_authority.forbidden_patterns.scan_roots[]' "$rules_file")

if ((matched_scan_dirs == 0)); then
  printf 'docs/maintainers/rules.json: forbidden_patterns.scan_roots matched no directories\n' >&2
  errors=$((errors + 1))
fi

while IFS= read -r root_file || [[ -n $root_file ]]; do
  root_file=${root_file%$'\r'}
  [[ -z $root_file ]] && continue
  if [[ -f "$root/$root_file" || -L "$root/$root_file" ]]; then
    printf '%s\0' "$root/$root_file" >>"$temporary/active-scan-files"
  fi
done < <("$jq_bin" -r '(.doc_authority.forbidden_patterns.scan_root_files // [])[]' "$rules_file")

active_files=()
while IFS= read -r -d '' f; do
  rel=${f#"$root"/}
  if ! is_allowlisted_historical "$rel"; then
    active_files+=("$f")
  fi
done <"$temporary/active-scan-files"

active_files_checked=${#active_files[@]}
if ((active_files_checked > 0)); then
  awk -v root_prefix="$root/" -v pat_file="$temporary/forbidden-patterns" '
    BEGIN {
      pcount = 0
      while ((rc = (getline pat < pat_file)) > 0) {
        sub(/\r$/, "", pat)
        if (pat != "") {
          pcount++
          pats[pcount] = pat
        }
      }
      close(pat_file)
      errs = 0
      for (fi = 1; fi < ARGC; fi++) {
        fname = ARGV[fi]
        ARGV[fi] = ""
        rel = fname
        if (index(rel, root_prefix) == 1) {
          rel = substr(rel, length(root_prefix) + 1)
        }
        line_no = 0
        while ((rc = (getline line < fname)) > 0) {
          line_no++
          sub(/\r$/, "", line)
          for (pi = 1; pi <= pcount; pi++) {
            if (index(line, pats[pi]) > 0) {
              printf "%s:%d: forbidden active reference \"%s\"\n", rel, line_no, pats[pi] > "/dev/stderr"
              errs++
            }
          }
        }
        if (rc < 0) exit 2
        close(fname)
      }
      printf "%d\n", errs
      exit 0
    }
  ' "${active_files[@]}" >"$temporary/forbidden-result"
  read -r forbidden_errs <"$temporary/forbidden-result"
  errors=$((errors + forbidden_errs))
fi

# 4. Verify maintained docs under required_roots are indexed in index_files
#    (skipping fenced code blocks and HTML comments inside index files).
index_files=()
while IFS= read -r idx_rel || [[ -n $idx_rel ]]; do
  idx_rel=${idx_rel%$'\r'}
  [[ -n $idx_rel ]] && index_files+=("$idx_rel")
done < <("$jq_bin" -r '.doc_authority.indexing.index_files[]' "$rules_file")

exclude_basenames=()
while IFS= read -r ex_base || [[ -n $ex_base ]]; do
  ex_base=${ex_base%$'\r'}
  [[ -n $ex_base ]] && exclude_basenames+=("$ex_base")
done < <("$jq_bin" -r '.doc_authority.indexing.exclude_basenames[]' "$rules_file")

is_excluded_basename() {
  local base=$1 item
  if ((${#exclude_basenames[@]} > 0)); then
    for item in "${exclude_basenames[@]}"; do
      if [[ $base == "$item" ]]; then
        return 0
      fi
    done
  fi
  return 1
}

readonly scheme_pattern='^[[:alpha:]][[:alnum:]+.-]*:'
: >"$temporary/indexed-paths"
for idx_rel in "${index_files[@]}"; do
  idx_abs="$root/$idx_rel"
  [[ ! -f $idx_abs ]] && continue
  idx_dir=${idx_abs%/*}
  awk '
    function extract_balanced_links(text,   len, pos, i, bs, depth, ch, k, j, m_bt, bt_end, found_bt, rest, inner, sp, matched_end) {
      len = length(text)
      pos = 1
      matched_end = 0
      while (pos <= len) {
        i = index(substr(text, pos), "[")
        if (i == 0) {
          break
        }
        pos = pos + i - 1
        bs = 0
        while (pos - 1 - bs >= 1 && substr(text, pos - 1 - bs, 1) == "\\") {
          bs++
        }
        if (bs % 2 == 1) {
          pos++
          continue
        }
        depth = 1
        j = pos + 1
        while (j <= len && depth > 0) {
          ch = substr(text, j, 1)
          if (ch == "\\") {
            j += 2
            continue
          }
          if (ch == "`") {
            k = j
            while (k <= len && substr(text, k, 1) == "`") {
              k++
            }
            found_bt = 0
            m_bt = k
            while (m_bt <= len) {
              if (substr(text, m_bt, 1) == "`") {
                bt_end = m_bt
                while (bt_end <= len && substr(text, bt_end, 1) == "`") {
                  bt_end++
                }
                if (bt_end - m_bt == k - j) {
                  j = bt_end
                  found_bt = 1
                  break
                }
                m_bt = bt_end
              } else {
                m_bt++
              }
            }
            if (!found_bt) {
              j = k
            }
            continue
          }
          if (ch == "[") {
            depth++
          } else if (ch == "]") {
            depth--
          }
          j++
        }
        if (depth == 0 && j <= len && substr(text, j, 1) == "(") {
          rest = substr(text, j)
          if (match(rest, /^\([^ \t\r\n)]+([ \t]+("[^"]*"|\047[^\047]*\047))?[ \t]*\)/)) {
            inner = substr(rest, 2, RLENGTH - 2)
            sp = match(inner, /[ \t]/)
            if (sp > 0) {
              print substr(inner, 1, sp - 1)
            } else {
              print inner
            }
            pos = j + RLENGTH
            matched_end = pos - 1
            continue
          }
        }
        pos++
      }
      return matched_end
    }
    function flush_buf(   matched_end, lb) {
      matched_end = extract_balanced_links(buf)
      if (matched_end > 0) {
        buf = substr(buf, matched_end + 1)
      }
      lb = index(buf, "[")
      if (lb > 0) {
        buf = substr(buf, lb)
      } else {
        buf = ""
      }
    }
    BEGIN { in_fence = 0; fchar = ""; flen = 0; in_comment = 0; buf = "" }
    {
      line = $0
      sub(/\r$/, "", line)
      if (in_fence) {
        if (match(line, /^[ \t]?[ \t]?[ \t]?(```+|~~~+)[ \t]*$/)) {
          trimmed = line
          gsub(/^[ \t]+|[ \t]+$/, "", trimmed)
          if (substr(trimmed, 1, 1) == fchar && length(trimmed) >= flen) {
            in_fence = 0
            fchar = ""
            flen = 0
          }
        }
        next
      }

      if (!in_comment) {
        if (match(line, /^[ \t]?[ \t]?[ \t]?(```+|~~~+)/)) {
          prefix = substr(line, 1, RLENGTH)
          sub(/^[ \t]*/, "", prefix)
          c = substr(prefix, 1, 1)
          rest = substr(line, RLENGTH + 1)
          if (!(c == "`" && index(rest, "`") > 0)) {
            in_fence = 1
            fchar = c
            flen = length(prefix)
            buf = ""
            next
          }
        }
      }

      # Strip HTML comments (single-line and multi-line) before extracting links,
      # preserving inline-code spans so literal `<!--` does not open a comment.
      clean = ""
      rem = line
      while (rem != "") {
        if (in_comment) {
          c_end = index(rem, "-->")
          if (c_end > 0) {
            rem = substr(rem, c_end + 3)
            in_comment = 0
          } else {
            rem = ""
          }
        } else if (match(rem, /(`+|<!--)/)) {
          tok = substr(rem, RSTART, RLENGTH)
          clean = clean substr(rem, 1, RSTART - 1)
          rem = substr(rem, RSTART + RLENGTH)
          if (tok == "<!--") {
            in_comment = 1
          } else {
            tlen = length(tok)
            pos = 1
            found = 0
            while (pos <= length(rem)) {
              if (substr(rem, pos, 1) == "`") {
                j = pos
                while (j <= length(rem) && substr(rem, j, 1) == "`") j++
                if (j - pos == tlen) {
                  clean = clean tok substr(rem, 1, j - 1)
                  rem = substr(rem, j)
                  found = 1
                  break
                }
                pos = j
              } else {
                pos++
              }
            }
            if (!found) {
              clean = clean tok rem
              rem = ""
            }
          }
        } else {
          clean = clean rem
          rem = ""
        }
      }

      if (buf == "" && index(clean, "[") == 0) {
        next
      }
      buf = buf clean "\n"
      if (index(buf, "](") > 0) {
        flush_buf()
      } else if (clean ~ /^[ \t]*$/ && !in_comment) {
        buf = ""
      }
    }
    END {
      if (buf != "" && index(buf, "](") > 0) {
        flush_buf()
      }
    }
  ' "$idx_abs" >"$temporary/idx-targets"
  while IFS= read -r target || [[ -n $target ]]; do
    [[ -z $target ]] && continue
    if [[ $target =~ $scheme_pattern || $target == //* ]]; then
      continue
    fi
    path=${target%%[?#]*}
    [[ -z $path ]] && continue
    if ! decode_path "$path"; then
      continue
    fi
    if [[ $decoded == /* ]]; then
      dest="$root/${decoded#/}"
    else
      dest="$idx_dir/$decoded"
    fi
    if [[ -f $dest || -L $dest ]]; then
      dest_dir=${dest%/*}
      dest_base=${dest##*/}
      if resolved_dir=$(cd -- "$dest_dir" 2>/dev/null && pwd -P); then
        norm_abs="$resolved_dir/$dest_base"
        if [[ $norm_abs == "$root/"* ]]; then
          printf '%s\n' "${norm_abs#"$root"/}" >>"$temporary/indexed-paths"
        fi
      fi
    fi
  done <"$temporary/idx-targets"
done

# Apply symlink aliases from rules.json (e.g., AGENTS.md -> docs/maintainers/agent-rules.md),
# verifying the actual symlink resolves to the configured target before crediting coverage.
"$jq_bin" -r '(.doc_authority.indexing.symlink_aliases // [])[] | [.link_path, .target_path] | @tsv' "$rules_file" >"$temporary/symlink-aliases"
while IFS=$'\t' read -r link_path target_path || [[ -n $link_path ]]; do
  target_path=${target_path%$'\r'}
  [[ -z $link_path || -z $target_path ]] && continue
  if [[ ! -L "$root/$link_path" ]]; then
    printf 'docs/maintainers/rules.json: symlink alias %s is not a symlink (expected target %s)\n' \
      "$link_path" "$target_path" >&2
    errors=$((errors + 1))
    continue
  fi
  if ! resolve_repo_file_path "$link_path"; then
    printf 'docs/maintainers/rules.json: symlink alias %s does not resolve to an in-repo file (expected %s)\n' \
      "$link_path" "$target_path" >&2
    errors=$((errors + 1))
    continue
  fi
  actual_alias_target=$resolved_repo_path
  if ! resolve_repo_file_path "$target_path"; then
    printf 'docs/maintainers/rules.json: symlink alias %s configured target %s does not resolve to an in-repo file\n' \
      "$link_path" "$target_path" >&2
    errors=$((errors + 1))
    continue
  fi
  expected_alias_target=$resolved_repo_path
  if [[ $actual_alias_target != "$expected_alias_target" ]]; then
    printf 'docs/maintainers/rules.json: symlink alias %s resolves to %s (expected %s)\n' \
      "$link_path" "$actual_alias_target" "$target_path" >&2
    errors=$((errors + 1))
    continue
  fi
  found_alias=0
  while IFS= read -r indexed || [[ -n $indexed ]]; do
    if [[ $indexed == "$link_path" ]]; then
      found_alias=1
      break
    fi
  done <"$temporary/indexed-paths"
  if ((found_alias == 1)); then
    printf '%s\n' "$target_path" >>"$temporary/indexed-paths"
  fi
done <"$temporary/symlink-aliases"

: >"$temporary/required-docs"
matched_req_dirs=0
while IFS= read -r req_root_pat || [[ -n $req_root_pat ]]; do
  req_root_pat=${req_root_pat%$'\r'}
  [[ -z $req_root_pat ]] && continue
  expand_root_dirs "$req_root_pat"
  if ((${#expanded_dirs[@]} > 0)); then
    matched_req_dirs=$((matched_req_dirs + ${#expanded_dirs[@]}))
    for rdir in "${expanded_dirs[@]}"; do
      find "$rdir" -type d \( -name supplied -o -name target \) -prune -o \
        \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/required-docs"
    done
  fi
done < <("$jq_bin" -r '.doc_authority.indexing.required_roots[]' "$rules_file")

if ((matched_req_dirs == 0)); then
  printf 'docs/maintainers/rules.json: indexing.required_roots matched no directories\n' >&2
  errors=$((errors + 1))
fi

indexed_docs_checked=0
all_required_docs=()
while IFS= read -r -d '' doc_abs; do
  all_required_docs+=("$doc_abs")
  doc_rel=${doc_abs#"$root"/}
  doc_base=${doc_rel##*/}
  if is_excluded_basename "$doc_base"; then
    continue
  fi
  indexed_docs_checked=$((indexed_docs_checked + 1))
  is_indexed=0
  while IFS= read -r indexed || [[ -n $indexed ]]; do
    if [[ $indexed == "$doc_rel" ]]; then
      is_indexed=1
      break
    fi
  done <"$temporary/indexed-paths"
  if ((is_indexed == 0)); then
    printf '%s: unindexed maintained document (missing from configured doc indexes)\n' "$doc_rel" >&2
    errors=$((errors + 1))
  fi
done <"$temporary/required-docs"

# 5. Validate YAML front-matter kind/status/owner_crate enums, YYYY-MM-DD dates,
#    superseded_by repo-file resolution, duplicate-key & plain-scalar checks,
#    required keys, unique IDs, and per-pattern mandatory enforce_roots.
"$jq_bin" -r '.doc_authority.front_matter.kinds[]' "$rules_file" >"$temporary/fm-kinds"
"$jq_bin" -r '.doc_authority.front_matter.statuses[]' "$rules_file" >"$temporary/fm-statuses"
"$jq_bin" -r '.doc_authority.front_matter.required_keys[]' "$rules_file" >"$temporary/fm-required-keys"

has_allowed_owners=0
: >"$temporary/fm-allowed-owners"
if "$jq_bin" -e '.doc_authority.front_matter | has("allowed_owner_crates")' "$rules_file" >/dev/null 2>&1; then
  has_allowed_owners=1
  "$jq_bin" -r '.doc_authority.front_matter.allowed_owner_crates[]' "$rules_file" >"$temporary/fm-allowed-owners"
fi

fm_enforce=0
if "$jq_bin" -e '.doc_authority.front_matter | has("enforce_roots")' "$rules_file" >/dev/null 2>&1; then
  fm_enforce=1
fi

fm_exclude_basenames=()
while IFS= read -r fm_ex_base || [[ -n $fm_ex_base ]]; do
  fm_ex_base=${fm_ex_base%$'\r'}
  [[ -n $fm_ex_base ]] && fm_exclude_basenames+=("$fm_ex_base")
done < <("$jq_bin" -r '(.doc_authority.front_matter.exclude_basenames // [])[]' "$rules_file")

fm_exclude_prefixes=()
while IFS= read -r fm_ex_pref || [[ -n $fm_ex_pref ]]; do
  fm_ex_pref=${fm_ex_pref%$'\r'}
  [[ -n $fm_ex_pref ]] && fm_exclude_prefixes+=("$fm_ex_pref")
done < <("$jq_bin" -r '(.doc_authority.front_matter.exclude_prefixes // [])[]' "$rules_file")

is_fm_excluded() {
  local rel=$1 base=${1##*/} item
  if ((${#fm_exclude_basenames[@]} > 0)); then
    for item in "${fm_exclude_basenames[@]}"; do
      if [[ $base == "$item" ]]; then
        return 0
      fi
    done
  fi
  if ((${#fm_exclude_prefixes[@]} > 0)); then
    for item in "${fm_exclude_prefixes[@]}"; do
      if [[ $rel == "$item"* ]]; then
        return 0
      fi
    done
  fi
  return 1
}

fm_files=()
if ((fm_enforce == 1)); then
  while IFS= read -r fm_root_pat || [[ -n $fm_root_pat ]]; do
    fm_root_pat=${fm_root_pat%$'\r'}
    [[ -z $fm_root_pat ]] && continue
    expand_root_dirs "$fm_root_pat"
    if ((${#expanded_dirs[@]} == 0)); then
      printf 'docs/maintainers/rules.json: front_matter.enforce_roots pattern "%s" matched no directories\n' "$fm_root_pat" >&2
      errors=$((errors + 1))
      continue
    fi
    : >"$temporary/fm-pat-docs"
    for fdir in "${expanded_dirs[@]}"; do
      find "$fdir" -type d \( -name supplied -o -name target \) -prune -o \
        \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/fm-pat-docs"
    done
    pat_file_count=0
    while IFS= read -r -d '' fm_abs; do
      fm_rel=${fm_abs#"$root"/}
      if is_fm_excluded "$fm_rel"; then
        continue
      fi
      fm_files+=("$fm_abs")
      pat_file_count=$((pat_file_count + 1))
    done <"$temporary/fm-pat-docs"
    if ((pat_file_count == 0)); then
      printf 'docs/maintainers/rules.json: front_matter.enforce_roots pattern "%s" matched no maintained markdown files\n' "$fm_root_pat" >&2
      errors=$((errors + 1))
    fi
  done < <("$jq_bin" -r '.doc_authority.front_matter.enforce_roots[]' "$rules_file")
elif ((${#all_required_docs[@]} > 0)); then
  fm_files=("${all_required_docs[@]}")
fi

: >"$temporary/fm-superseded-checks"
fm_checked=0
if ((${#fm_files[@]} > 0)); then
  awk \
    -v root_prefix="$root/" \
    -v enforce="$fm_enforce" \
    -v has_allowed_owners="$has_allowed_owners" \
    -v kinds_file="$temporary/fm-kinds" \
    -v statuses_file="$temporary/fm-statuses" \
    -v owners_file="$temporary/fm-allowed-owners" \
    -v req_file="$temporary/fm-required-keys" \
    -v sup_checks_file="$temporary/fm-superseded-checks" '
    function trim_raw_yaml_val(v) {
      sub(/^[ \t]+/, "", v)
      if (substr(v, 1, 1) == "#") {
        return ""
      }
      sub(/[ \t]+#.*$/, "", v)
      sub(/[ \t]+$/, "", v)
      return v
    }
    function is_valid_iso_date(d,   y, m, day, max_d) {
      if (d !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/) {
        return 0
      }
      y = substr(d, 1, 4) + 0
      m = substr(d, 6, 2) + 0
      day = substr(d, 9, 2) + 0
      if (m < 1 || m > 12 || day < 1) {
        return 0
      }
      if (m == 2) {
        max_d = ((y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)) ? 29 : 28
      } else if (m == 4 || m == 6 || m == 9 || m == 11) {
        max_d = 30
      } else {
        max_d = 31
      }
      return (day <= max_d)
    }
    function is_valid_rel_path(p) {
      if (p !~ /^[A-Za-z0-9._\/-]+$/) {
        return 0
      }
      if (substr(p, 1, 1) == "/" || p == ".." || p ~ /(^|\/)\.\.(\/|$)/) {
        return 0
      }
      return 1
    }
    BEGIN {
      while ((rc = (getline k < kinds_file)) > 0) {
        sub(/\r$/, "", k)
        if (k != "") valid_kind[k] = 1
      }
      close(kinds_file)
      while ((rc = (getline s < statuses_file)) > 0) {
        sub(/\r$/, "", s)
        if (s != "") valid_status[s] = 1
      }
      close(statuses_file)
      while ((rc = (getline o < owners_file)) > 0) {
        sub(/\r$/, "", o)
        if (o != "") valid_owner[o] = 1
      }
      close(owners_file)
      strict_scalar["id"] = 1
      strict_scalar["kind"] = 1
      strict_scalar["status"] = 1
      strict_scalar["owner_crate"] = 1
      strict_scalar["superseded_by"] = 1
      strict_scalar["updated"] = 1
      req_count = 0
      while ((rc = (getline rk < req_file)) > 0) {
        sub(/\r$/, "", rk)
        if (rk != "") {
          req_count++
          req_keys[req_count] = rk
          strict_scalar[rk] = 1
        }
      }
      close(req_file)
      # Legacy pre-Phase-2 vocabularies retained only when enforce_roots is absent.
      legacy_research_kind["report"] = 1
      legacy_research_kind["prompt"] = 1
      legacy_research_kind["template"] = 1
      legacy_status["proposed-contract"] = 1
      legacy_status["maintainer-guidance"] = 1
      legacy_status["approved"] = 1

      checked = 0
      errs = 0
      for (fi = 1; fi < ARGC; fi++) {
        fname = ARGV[fi]
        ARGV[fi] = ""
        rel = fname
        if (index(rel, root_prefix) == 1) {
          rel = substr(rel, length(root_prefix) + 1)
        }
        if (rel in seen_file) {
          continue
        }
        seen_file[rel] = 1
        rc = (getline first < fname)
        if (rc < 0) exit 2
        if (rc == 0) {
          close(fname)
          if (enforce) {
            printf "%s: missing required YAML front matter\n", rel > "/dev/stderr"
            errs++
          }
          continue
        }
        sub(/\r$/, "", first)
        if (first !~ /^---[ \t]*$/) {
          close(fname)
          if (enforce) {
            printf "%s: missing required YAML front matter\n", rel > "/dev/stderr"
            errs++
          }
          continue
        }
        checked++
        closed = 0
        last_key = ""
        delete keys
        while ((rc = (getline line < fname)) > 0) {
          sub(/\r$/, "", line)
          if (line ~ /^(---|\.\.\.)[ \t]*$/) {
            closed = 1
            break
          }
          if (line ~ /^[ \t]*$/ || line ~ /^[ \t]*#/) {
            continue
          }
          if (line ~ /^[ \t]/) {
            if (last_key != "" && (last_key in strict_scalar)) {
              printf "%s: multiline value not allowed for front-matter key \"%s\"\n", rel, last_key > "/dev/stderr"
              errs++
            }
            continue
          }
          if (match(line, /^[a-z][a-z0-9_]*[ \t]*:/)) {
            kname = substr(line, 1, RLENGTH - 1)
            sub(/[ \t]+$/, "", kname)
            last_key = kname
            if (kname in keys) {
              printf "%s: duplicate front-matter key \"%s\"\n", rel, kname > "/dev/stderr"
              errs++
              continue
            }
            kval = trim_raw_yaml_val(substr(line, RLENGTH + 1))
            keys[kname] = kval
          } else {
            printf "%s: invalid top-level YAML front-matter entry \"%s\"\n", rel, line > "/dev/stderr"
            errs++
            last_key = ""
          }
        }
        if (rc < 0) exit 2
        close(fname)
        if (!closed) {
          printf "%s: unclosed YAML front matter\n", rel > "/dev/stderr"
          errs++
          continue
        }
        if ("kind" in keys && (keys["kind"] != "" || (!enforce && !("owner_crate" in keys)))) {
          kv = keys["kind"]
          if (!(kv in valid_kind) && !(!enforce && index(rel, "docs/research/") == 1 && (kv in legacy_research_kind))) {
            printf "%s: invalid front-matter kind \"%s\"\n", rel, kv > "/dev/stderr"
            errs++
          }
        }
        if ("status" in keys && (keys["status"] != "" || (!enforce && !("owner_crate" in keys)))) {
          sv = keys["status"]
          if (!(sv in valid_status) && !(!enforce && !("owner_crate" in keys) && (sv in legacy_status))) {
            printf "%s: invalid front-matter status \"%s\"\n", rel, sv > "/dev/stderr"
            errs++
          }
        }
        if (enforce || ("owner_crate" in keys)) {
          for (ri = 1; ri <= req_count; ri++) {
            rk = req_keys[ri]
            if (!(rk in keys) || keys[rk] == "") {
              printf "%s: missing required front-matter key \"%s\"\n", rel, rk > "/dev/stderr"
              errs++
            }
          }
        }
        if ("owner_crate" in keys && keys["owner_crate"] != "") {
          ov = keys["owner_crate"]
          if (has_allowed_owners) {
            if (!(ov in valid_owner)) {
              printf "%s: invalid front-matter owner_crate \"%s\"\n", rel, ov > "/dev/stderr"
              errs++
            }
          } else if (ov !~ /^[a-z0-9][a-z0-9_-]*$/) {
            printf "%s: invalid front-matter owner_crate \"%s\" (expected unquoted plain scalar)\n", rel, ov > "/dev/stderr"
            errs++
          }
        }
        if ("updated" in keys && keys["updated"] != "") {
          uv = keys["updated"]
          if (!is_valid_iso_date(uv)) {
            printf "%s: invalid front-matter updated date \"%s\" (expected unquoted YYYY-MM-DD)\n", rel, uv > "/dev/stderr"
            errs++
          }
        }
        sv_now = ("status" in keys) ? keys["status"] : ""
        has_sb = ("superseded_by" in keys)
        sb = has_sb ? keys["superseded_by"] : ""
        if (sv_now == "superseded") {
          if (!has_sb || sb == "" || sb == "null") {
            printf "%s: front-matter status \"superseded\" requires non-null superseded_by repo file path\n", rel > "/dev/stderr"
            errs++
          } else if (!is_valid_rel_path(sb)) {
            printf "%s: invalid front-matter superseded_by \"%s\" (expected unquoted repo-relative file path)\n", rel, sb > "/dev/stderr"
            errs++
          } else {
            printf "%s\t%s\n", rel, sb >> sup_checks_file
          }
        } else if (has_sb && sb != "") {
          if (sb != "null") {
            if (sv_now == "partial") {
              if (!is_valid_rel_path(sb)) {
                printf "%s: invalid front-matter superseded_by \"%s\" (expected unquoted repo-relative file path or null)\n", rel, sb > "/dev/stderr"
                errs++
              } else {
                printf "%s\t%s\n", rel, sb >> sup_checks_file
              }
            } else if (enforce || ("owner_crate" in keys)) {
              printf "%s: front-matter superseded_by must be null when status is \"%s\" (got \"%s\")\n", rel, sv_now, sb > "/dev/stderr"
              errs++
            }
          }
        }
        if ("id" in keys && keys["id"] != "") {
          doc_id = keys["id"]
          if (doc_id !~ /^[A-Za-z0-9][A-Za-z0-9._-]*$/) {
            printf "%s: invalid front-matter id \"%s\" (must be an unquoted plain scalar)\n", rel, doc_id > "/dev/stderr"
            errs++
          } else if (doc_id in seen_id) {
            printf "%s: duplicate front-matter id \"%s\" (also in %s)\n", rel, doc_id, seen_id[doc_id] > "/dev/stderr"
            errs++
          } else {
            seen_id[doc_id] = rel
          }
        }
      }
      close(sup_checks_file)
      printf "%d %d\n", checked, errs
      exit 0
    }
  ' "${fm_files[@]}" >"$temporary/fm-result"
  read -r fm_checked fm_errs <"$temporary/fm-result"
  errors=$((errors + fm_errs))
  while IFS=$'\t' read -r doc_rel sb_path || [[ -n ${doc_rel:-} ]]; do
    [[ -z ${doc_rel:-} || -z ${sb_path:-} ]] && continue
    if ! check_repo_file_exists "$sb_path"; then
      printf '%s: front-matter superseded_by target does not exist as a repo file: %s\n' "$doc_rel" "$sb_path" >&2
      errors=$((errors + 1))
    fi
  done <"$temporary/fm-superseded-checks"
fi

if ((errors > 0)); then
  exit 1
fi
printf 'Verified doc metadata: %s rules paths, %s @spec refs, %s active docs, %s indexed docs, %s front-matter docs.\n' \
  "$declared_checked" "$spec_refs_checked" "$active_files_checked" "$indexed_docs_checked" "$fm_checked"
