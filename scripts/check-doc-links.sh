#!/usr/bin/env bash
# Executable, Bash 3.2+; BSD/GNU find (-print0), awk, mktemp, and rm on macOS/Linux.
# Checks inline repository-local Markdown links and GFM #anchor fragments.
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

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P) || exit 1
root=$(cd -- "${1:-$script_dir/..}" && pwd -P) || exit 1
readonly root
temporary=$(mktemp -d "${TMPDIR:-/tmp}/frost-doc-links.XXXXXX") || exit 1
readonly temporary
trap 'rm -rf -- "$temporary"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# A file list preserves spaces/newlines and lets discovery failures propagate.
find "$root" -maxdepth 1 \( -type f -o -type l \) -name '*.md' \
  -print0 >"$temporary/files"
if [[ -d $root/docs ]]; then
  find "$root/docs" -type d -name supplied -prune -o \
    \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/files"
fi
# Package documents: README, changelog, and docs of each workspace member.
if [[ -d $root/crates ]]; then
  find "$root/crates" -type d \( -name supplied -o -name target \) -prune -o \
    \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/files"
fi
# OpenSpec specifications, proposals, designs, tasks, and evidence docs.
if [[ -d $root/openspec ]]; then
  find "$root/openspec" -type d -name supplied -prune -o \
    \( -type f -o -type l \) -name '*.md' -print0 >>"$temporary/files"
fi
# Active verification policy/catalog READMEs (verbatim historical archive subtrees excluded).
for active_readme in \
  "$root/verification/archive/README.md" \
  "$root/verification/catalog/README.md" \
  "$root/verification/coverage/README.md" \
  "$root/verification/crate-standards-validation/README.md" \
  "$root/verification/integer-optimizations/README.md" \
  "$root/verification/mutation/README.md"; do
  if [[ -f $active_readme || -L $active_readme ]]; then
    printf '%s\0' "$active_readme" >>"$temporary/files"
  fi
done

# Set decoded in the caller; never evaluate the URL as shell code.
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

# Extract inline Markdown link targets across a batch of files in one awk call,
# skipping fenced code blocks and preserving multiline labels, optional link
# titles, and arbitrary filenames (spaces, newlines, "=").
# Output format: "<index>\t<target>".
extract_links_batch() {
  local base_idx=$1
  shift
  awk -v base_idx="$base_idx" '
    function extract_balanced_links(text, idx_out,   len, pos, i, bs, depth, ch, k, j, m_bt, bt_end, found_bt, rest, inner, sp, target, matched_end) {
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
              target = substr(inner, 1, sp - 1)
            } else {
              target = inner
            }
            printf "%d\t%s\n", idx_out, target
            pos = j + RLENGTH
            matched_end = pos - 1
            continue
          }
        }
        pos++
      }
      return matched_end
    }
    function flush_links(idx_out,   matched_end, lb) {
      matched_end = extract_balanced_links(buf, idx_out)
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
    function strip_html_comments(s,   out, rem, c_end, tok, tlen, pos, j, found) {
      out = ""
      rem = s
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
          out = out substr(rem, 1, RSTART - 1)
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
                  out = out tok substr(rem, 1, j - 1)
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
              out = out tok rem
              rem = ""
            }
          }
        } else {
          out = out rem
          rem = ""
        }
      }
      return out
    }
    BEGIN {
      for (fi = 1; fi < ARGC; fi++) {
        fname = ARGV[fi]
        ARGV[fi] = ""
        idx_out = base_idx + fi - 1
        in_fence = 0
        in_comment = 0
        fchar = ""
        flen = 0
        buf = ""
        while ((rc = (getline line < fname)) > 0) {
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
            continue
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
                continue
              }
            }
          }
          clean = strip_html_comments(line)
          if (buf == "" && index(clean, "[") == 0) {
            continue
          }
          buf = buf clean "\n"
          if (index(buf, "](") > 0) {
            flush_links(idx_out)
          } else if (clean ~ /^[ \t]*$/ && !in_comment) {
            buf = ""
          }
        }
        if (rc < 0) {
          exit 1
        }
        close(fname)
        if (buf != "" && index(buf, "](") > 0) {
          flush_links(idx_out)
        }
      }
      exit 0
    }
  ' "$@"
}

# Extract GitHub-flavored heading slugs (with duplicate -1/-2 suffixes) and
# explicit HTML id/name anchors across a batch of files in one awk call,
# skipping YAML front matter and fenced code blocks.
# Output format: "<index>\t<anchor>".
extract_anchors_batch() {
  local base_idx=$1
  shift
  awk -v base_idx="$base_idx" '
    function strip_emphasis(s,   out, prev, nxt, k, j) {
      # Strip paired __strong__ and _em_ at non-alnum boundaries while preserving
      # intraword underscores like foo_bar or jiff-0_2.
      out = s
      while (match(out, /(^|[^[:alnum:]])__([^_]|_[^_])+__([^[:alnum:]]|$)/)) {
        k = RSTART
        j = RLENGTH
        prev = substr(out, k, 1)
        if (prev !~ /[[:alnum:]]/ && prev != "_") {
          k++
          j--
        }
        nxt = substr(out, k + j - 1, 1)
        if (nxt !~ /[[:alnum:]]/ && nxt != "_") {
          j--
        }
        out = substr(out, 1, k - 1) substr(out, k + 2, j - 4) substr(out, k + j)
      }
      while (match(out, /(^|[^[:alnum:]])_[^_]+_([^[:alnum:]]|$)/)) {
        k = RSTART
        j = RLENGTH
        prev = substr(out, k, 1)
        if (prev !~ /[[:alnum:]]/ && prev != "_") {
          k++
          j--
        }
        nxt = substr(out, k + j - 1, 1)
        if (nxt !~ /[[:alnum:]]/ && nxt != "_") {
          j--
        }
        out = substr(out, 1, k - 1) substr(out, k + 1, j - 2) substr(out, k + j)
      }
      return out
    }

    function strip_inline_code_for_html(s,   out, pos, j, found, rest, ticks, tlen) {
      out = ""
      rest = s
      while (match(rest, /`+/)) {
        out = out substr(rest, 1, RSTART - 1)
        ticks = substr(rest, RSTART, RLENGTH)
        tlen = RLENGTH
        rest = substr(rest, RSTART + RLENGTH)
        pos = 1
        found = 0
        while (pos <= length(rest)) {
          if (substr(rest, pos, 1) == "`") {
            j = pos
            while (j <= length(rest) && substr(rest, j, 1) == "`") j++
            if (j - pos == tlen) {
              rest = substr(rest, j)
              found = 1
              break
            }
            pos = j
          } else {
            pos++
          }
        }
        if (!found) {
          out = out ticks rest
          rest = ""
        }
      }
      return out rest
    }

    function emit_html_anchors(idx_out, line,   clean, tag, is_a, attrs, val, q) {
      if (index(line, "<") == 0) {
        return
      }
      clean = strip_inline_code_for_html(line)
      while (match(clean, /<[A-Za-z][A-Za-z0-9-]*[ \t][^>]*>/)) {
        tag = substr(clean, RSTART, RLENGTH)
        clean = substr(clean, RSTART + RLENGTH)
        is_a = (tag ~ /^<[Aa][ \t]/)
        attrs = tag
        if (match(attrs, /[ \t][Ii][Dd][ \t]*=[ \t]*("[^"]*"|\047[^\047]*\047|[^ \t"\047>\/]+)/)) {
          val = substr(attrs, RSTART, RLENGTH)
          sub(/^[ \t][Ii][Dd][ \t]*=[ \t]*/, "", val)
          q = substr(val, 1, 1)
          if (q == "\"" || q == "\047") {
            val = substr(val, 2, length(val) - 2)
          }
          if (val != "") printf "%d\t%s\n", idx_out, val
        }
        if (is_a && match(attrs, /[ \t][Nn][Aa][Mm][Ee][ \t]*=[ \t]*("[^"]*"|\047[^\047]*\047|[^ \t"\047>\/]+)/)) {
          val = substr(attrs, RSTART, RLENGTH)
          sub(/^[ \t][Nn][Aa][Mm][Ee][ \t]*=[ \t]*/, "", val)
          q = substr(val, 1, 1)
          if (q == "\"" || q == "\047") {
            val = substr(val, 2, length(val) - 2)
          }
          if (val != "") printf "%d\t%s\n", idx_out, val
        }
      }
    }

    function unwrap_links(s,   res, pre, m, inner, rest, lb, rb) {
      res = s
      while (match(res, /!?\[[^]]*\]\([^)]*\)/)) {
        pre = substr(res, 1, RSTART - 1)
        m = substr(res, RSTART, RLENGTH)
        rest = substr(res, RSTART + RLENGTH)
        lb = index(m, "[")
        rb = index(m, "](")
        inner = substr(m, lb + 1, rb - lb - 1)
        res = pre inner rest
      }
      while (match(res, /!?\[[^]]*\]\[[^]]*\]/)) {
        pre = substr(res, 1, RSTART - 1)
        m = substr(res, RSTART, RLENGTH)
        rest = substr(res, RSTART + RLENGTH)
        lb = index(m, "[")
        rb = index(m, "][")
        inner = substr(m, lb + 1, rb - lb - 1)
        res = pre inner rest
      }
      return res
    }

    function unescape_punct(s,   out, i, n, c, nxt) {
      out = ""
      n = length(s)
      for (i = 1; i <= n; i++) {
        c = substr(s, i, 1)
        if (c == "\\" && i < n) {
          nxt = substr(s, i + 1, 1)
          if (nxt ~ /[[:punct:]]/) {
            out = out nxt
            i++
            continue
          }
        }
        out = out c
      }
      return out
    }

    function render_heading(raw,   s, out, rest, m_start, m_len, ticks, tlen, pos, j, found, seg, code_txt) {
      s = unwrap_links(raw)
      out = ""
      rest = s
      while (match(rest, /`+/)) {
        m_start = RSTART
        m_len = RLENGTH
        ticks = substr(rest, m_start, m_len)
        tlen = m_len
        seg = substr(rest, 1, m_start - 1)
        gsub(/<[^>]*>/, "", seg)
        seg = unescape_punct(seg)
        out = out strip_emphasis(seg)
        rest = substr(rest, m_start + m_len)
        pos = 1
        found = 0
        while (pos <= length(rest)) {
          if (substr(rest, pos, 1) == "`") {
            j = pos
            while (j <= length(rest) && substr(rest, j, 1) == "`") j++
            if (j - pos == tlen) {
              code_txt = substr(rest, 1, pos - 1)
              out = out code_txt
              rest = substr(rest, j)
              found = 1
              break
            }
            pos = j
          } else {
            pos++
          }
        }
        if (!found) {
          seg = rest
          gsub(/<[^>]*>/, "", seg)
          out = out ticks unescape_punct(seg)
          rest = ""
        }
      }
      if (rest != "") {
        seg = rest
        gsub(/<[^>]*>/, "", seg)
        out = out strip_emphasis(unescape_punct(seg))
      }
      return out
    }

    function slugify(text,   s, out, i, n, ch) {
      s = text
      gsub(/^[ \t]+|[ \t]+$/, "", s)
      s = tolower(s)
      # Strip common UTF-8 punctuation (en/em dashes, curly quotes, ellipsis, section, middle dot).
      gsub(/\342\200\223|\342\200\224|\342\200\230|\342\200\231|\342\200\234|\342\200\235|\342\200\246|\302\247|\302\267/, "", s)
      gsub(/\302\240/, " ", s)
      out = ""
      n = length(s)
      for (i = 1; i <= n; i++) {
        ch = substr(s, i, 1)
        if (ch == " " || ch == "\t") {
          out = out "-"
        } else if (ch ~ /[a-z0-9_-]/) {
          out = out ch
        } else if (ch >= "\200") {
          out = out ch
        }
      }
      return out
    }

    function emit_heading_slug(idx_out, raw_heading,   rendered, base, cnt, cand, slug) {
      rendered = render_heading(raw_heading)
      base = slugify(rendered)
      if (base != "") {
        if (base in used) {
          cnt = base_count[base] + 0
          do {
            cnt++
            cand = base "-" cnt
          } while (cand in used)
          base_count[base] = cnt
          slug = cand
        } else {
          base_count[base] = 0
          slug = base
        }
        used[slug] = 1
        printf "%d\t%s\n", idx_out, slug
      }
    }

    function strip_html_comments(s,   out, rem, c_end, tok, tlen, pos, j, found) {
      out = ""
      rem = s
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
          out = out substr(rem, 1, RSTART - 1)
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
                  out = out tok substr(rem, 1, j - 1)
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
              out = out tok rem
              rem = ""
            }
          }
        } else {
          out = out rem
          rem = ""
        }
      }
      return out
    }

    BEGIN {
      for (fi = 1; fi < ARGC; fi++) {
        fname = ARGV[fi]
        ARGV[fi] = ""
        idx_out = base_idx + fi - 1
        in_fm = 0
        in_fence = 0
        in_comment = 0
        fchar = ""
        flen = 0
        line_no = 0
        prev_para = ""
        delete used
        delete base_count
        while ((rc = (getline line < fname)) > 0) {
          line_no++
          sub(/\r$/, "", line)
          if (line_no == 1 && line ~ /^---[ \t]*$/) {
            in_fm = 1
            prev_para = ""
            continue
          }
          if (in_fm) {
            if (line ~ /^(---|\.\.\.)[ \t]*$/) {
              in_fm = 0
            }
            prev_para = ""
            continue
          }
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
            prev_para = ""
            continue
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
                prev_para = ""
                continue
              }
            }
          }

          was_in_comment = in_comment
          clean = strip_html_comments(line)
          if ((was_in_comment || in_comment || clean != line) && clean ~ /^[ \t]*$/) {
            prev_para = ""
            continue
          }

          emit_html_anchors(idx_out, clean)

          if (prev_para != "" && clean ~ /^[ \t]?[ \t]?[ \t]?(=+|-+)[ \t]*$/) {
            emit_heading_slug(idx_out, prev_para)
            prev_para = ""
            continue
          }

          if (match(clean, /^[ \t]?[ \t]?[ \t]?(######|#####|####|###|##|#)([ \t]|$)/)) {
            heading = substr(clean, RLENGTH + 1)
            sub(/^[ \t]+/, "", heading)
            sub(/[ \t]+#+[ \t]*$/, "", heading)
            if (heading ~ /^#+[ \t]*$/) {
              heading = ""
            }
            emit_heading_slug(idx_out, heading)
            prev_para = ""
            continue
          }

          if (clean ~ /^[ \t]*$/ \
              || clean ~ /^[ \t]?[ \t]?[ \t]?(>|[-*+][ \t]|[0-9]+\.[ \t]|\||(\*[ \t]*){3,}$|(_[ \t]*){3,}$)/ \
              || (prev_para == "" && clean ~ /^(    |\t)/)) {
            prev_para = ""
          } else {
            para_seg = clean
            gsub(/^[ \t]+|[ \t]+$/, "", para_seg)
            if (prev_para == "") {
              prev_para = para_seg
            } else {
              prev_para = prev_para " " para_seg
            }
          }
        }
        if (rc < 0) {
          exit 1
        }
        close(fname)
      }
      exit 0
    }
  ' "$@"
}

files=()
while IFS= read -r -d '' file; do
  if [[ ! -f $file || ! -r $file ]]; then
    printf 'Cannot read Markdown file: %s\n' "${file#"$root"/}" >&2
    exit 1
  fi
  files+=("$file")
done <"$temporary/files"

readonly batch_size=250
: >"$temporary/all-links"
total_files=${#files[@]}
offset=0
while ((offset < total_files)); do
  extract_links_batch "$offset" "${files[@]:offset:batch_size}" >>"$temporary/all-links" || exit 1
  offset=$((offset + batch_size))
done

readonly scheme_pattern='^[[:alpha:]][[:alnum:]+.-]*:'
checked=0
errors=0
decoded=
anchor_dest_files=()
anchor_dest_count=0
anchor_check_src=()
anchor_check_target=()
anchor_check_dest_idx=()
anchor_check_anchor=()
anchor_check_count=0

register_anchor_dest() {
  local dest=$1 i
  for ((i = 0; i < anchor_dest_count; i++)); do
    if [[ ${anchor_dest_files[i]} == "$dest" ]]; then
      registered_dest_idx=$i
      return 0
    fi
  done
  registered_dest_idx=$anchor_dest_count
  anchor_dest_files[anchor_dest_count]=$dest
  anchor_dest_count=$((anchor_dest_count + 1))
}

# Verify lexically that a local link stays within $root BEFORE existence checks.
# Leading "/" resolves against $root; relative links resolve from src_file's directory.
check_lexical_containment() {
  local src_file=$1 link_path=$2 combined
  if [[ $link_path == /* ]]; then
    combined=${link_path#/}
  else
    local rel_src=${src_file#"$root"/}
    local base_dir=''
    if [[ $rel_src == */* ]]; then
      base_dir=${rel_src%/*}
    fi
    if [[ -n $base_dir ]]; then
      combined="$base_dir/$link_path"
    else
      combined=$link_path
    fi
  fi

  local depth=0 part rest=$combined
  while :; do
    if [[ $rest == */* ]]; then
      part=${rest%%/*}
      rest=${rest#*/}
    else
      part=$rest
      rest=
    fi
    if [[ -n $part && $part != . ]]; then
      if [[ $part == .. ]]; then
        if ((depth == 0)); then
          return 1
        fi
        depth=$((depth - 1))
      else
        depth=$((depth + 1))
      fi
    fi
    if [[ -z $rest ]]; then
      break
    fi
  done
  return 0
}

last_phys_parent_in=
last_phys_parent_out=
resolved_phys_dir=

resolve_phys_dir() {
  local dir_path=$1
  if [[ $dir_path == "$last_phys_parent_in" && -n $last_phys_parent_out ]]; then
    resolved_phys_dir=$last_phys_parent_out
    return 0
  fi
  resolved_phys_dir=$(cd -- "$dir_path" 2>/dev/null && pwd -P) || return 1
  last_phys_parent_in=$dir_path
  last_phys_parent_out=$resolved_phys_dir
}

# Verify physical repo-root containment for every existing local path, resolving
# both intermediate directory symlinks and leaf symlink chains.
check_physical_containment() {
  local dest=$1
  while [[ $dest == */ && $dest != / ]]; do
    dest=${dest%/}
  done
  if [[ -d $dest && ! -L $dest ]]; then
    resolve_phys_dir "$dest" || return 1
    [[ $resolved_phys_dir == "$root" || $resolved_phys_dir == "$root/"* ]]
    return $?
  fi

  local cur=$dest hops=0 parent base phys_parent ltarget
  while :; do
    while [[ $cur == */ && $cur != / ]]; do
      cur=${cur%/}
    done
    if [[ $cur == */* ]]; then
      parent=${cur%/*}
      base=${cur##*/}
      [[ -z $parent ]] && parent=/
    else
      parent=.
      base=$cur
    fi
    resolve_phys_dir "$parent" || return 1
    phys_parent=$resolved_phys_dir
    if [[ $phys_parent != "$root" && $phys_parent != "$root/"* ]]; then
      return 1
    fi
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

  local phys_final
  if [[ -d $cur ]]; then
    resolve_phys_dir "$cur" || return 1
    phys_final=$resolved_phys_dir
  else
    phys_final=$phys_parent
  fi
  [[ $phys_final == "$root" || $phys_final == "$root/"* ]]
}

registered_dest_idx=0
while IFS=$'\t' read -r file_idx target || [[ -n ${file_idx:-} ]]; do
  if [[ -z ${target:-} ]]; then
    continue
  fi
  if [[ $target =~ $scheme_pattern || $target == //* ]]; then
    continue
  fi
  file=${files[file_idx]}
  path=${target%%[?#]*}
  fragment=
  has_fragment=0
  if [[ $target == *#* ]]; then
    fragment=${target#*#}
    has_fragment=1
  fi
  if [[ -z $path ]]; then
    if ((has_fragment == 0)) || [[ -z $fragment ]]; then
      continue
    fi
    checked=$((checked + 1))
    if ! decode_path "$fragment"; then
      printf '%s: invalid NUL in anchor %s\n' "${file#"$root"/}" "$target" >&2
      errors=$((errors + 1))
      continue
    fi
    register_anchor_dest "$file"
    anchor_check_src[anchor_check_count]=${file#"$root"/}
    anchor_check_target[anchor_check_count]=$target
    anchor_check_dest_idx[anchor_check_count]=$registered_dest_idx
    anchor_check_anchor[anchor_check_count]=$decoded
    anchor_check_count=$((anchor_check_count + 1))
    continue
  fi
  checked=$((checked + 1))
  if ! decode_path "$path"; then
    printf '%s: invalid NUL in link %s\n' "${file#"$root"/}" "$target" >&2
    errors=$((errors + 1))
    continue
  fi
  decoded_path=$decoded
  if ! check_lexical_containment "$file" "$decoded_path"; then
    printf '%s: link escapes repository root %s\n' "${file#"$root"/}" "$target" >&2
    errors=$((errors + 1))
    continue
  fi
  if [[ $decoded_path == /* ]]; then
    destination="$root/${decoded_path#/}"
    if [[ ! -e $destination ]]; then
      if [[ -e $decoded_path ]]; then
        printf '%s: absolute link outside repository root %s\n' "${file#"$root"/}" "$target" >&2
      else
        printf '%s: missing %s\n' "${file#"$root"/}" "$target" >&2
      fi
      errors=$((errors + 1))
      continue
    fi
  else
    destination=${file%/*}/$decoded_path
    if [[ ! -e $destination ]]; then
      printf '%s: missing %s\n' "${file#"$root"/}" "$target" >&2
      errors=$((errors + 1))
      continue
    fi
  fi
  if ! check_physical_containment "$destination"; then
    printf '%s: link escapes repository root %s\n' "${file#"$root"/}" "$target" >&2
    errors=$((errors + 1))
    continue
  fi
  if ((has_fragment == 1)) && [[ -n $fragment && -f $destination ]]; then
    case $decoded_path in
      *.md | *.MD | *.markdown | *.MARKDOWN)
        if ! decode_path "$fragment"; then
          printf '%s: invalid NUL in anchor %s\n' "${file#"$root"/}" "$target" >&2
          errors=$((errors + 1))
          continue
        fi
        register_anchor_dest "$destination"
        anchor_check_src[anchor_check_count]=${file#"$root"/}
        anchor_check_target[anchor_check_count]=$target
        anchor_check_dest_idx[anchor_check_count]=$registered_dest_idx
        anchor_check_anchor[anchor_check_count]=$decoded
        anchor_check_count=$((anchor_check_count + 1))
        ;;
    esac
  fi
done <"$temporary/all-links"

if ((anchor_dest_count > 0)); then
  : >"$temporary/all-anchors"
  offset=0
  while ((offset < anchor_dest_count)); do
    extract_anchors_batch "$offset" "${anchor_dest_files[@]:offset:batch_size}" >>"$temporary/all-anchors" || exit 1
    offset=$((offset + batch_size))
  done
  for ((i = 0; i < anchor_check_count; i++)); do
    needle=${anchor_check_anchor[i]}
    dest_idx=${anchor_check_dest_idx[i]}
    found_anchor=0
    if [[ $needle != *$'\n'* ]]; then
      expected_row=$dest_idx$'\t'$needle
      while IFS= read -r row || [[ -n $row ]]; do
        if [[ $row == "$expected_row" ]]; then
          found_anchor=1
          break
        fi
      done <"$temporary/all-anchors"
    fi
    if ((found_anchor == 0)); then
      printf '%s: missing anchor %s\n' "${anchor_check_src[i]}" "${anchor_check_target[i]}" >&2
      errors=$((errors + 1))
    fi
  done
fi

if ((errors > 0)); then
  exit 1
fi
printf 'Verified %s repository-local documentation links.\n' "$checked"
