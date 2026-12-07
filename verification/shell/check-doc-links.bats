#!/usr/bin/env bats

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/check-doc-links.sh"
  frost_fixture="$BATS_TEST_TMPDIR/doc links anchors"
  mkdir -p "$frost_fixture/docs"
}

@test "scans openspec and all active verification READMEs while skipping verbatim historical archives (L7)" {
  mkdir -p \
    "$frost_fixture/openspec/changes/demo/specs/alpha" \
    "$frost_fixture/verification/archive/old-run" \
    "$frost_fixture/verification/catalog" \
    "$frost_fixture/verification/coverage" \
    "$frost_fixture/verification/crate-standards-validation" \
    "$frost_fixture/verification/integer-optimizations" \
    "$frost_fixture/verification/mutation" \
    "$frost_fixture/verification/historical-archive"
  printf '# Target\n' >"$frost_fixture/docs/target.md"
  printf '[ok](../../../../../docs/target.md#target)\n' \
    >"$frost_fixture/openspec/changes/demo/specs/alpha/spec.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/archive/README.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/catalog/README.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/coverage/README.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/crate-standards-validation/README.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/integer-optimizations/README.md"
  printf '[ok](../../docs/target.md#target)\n' \
    >"$frost_fixture/verification/mutation/README.md"
  printf '[historical-broken](does-not-exist.md)\n' \
    >"$frost_fixture/verification/archive/old-run/README.md"
  printf '[historical-broken](does-not-exist.md)\n' \
    >"$frost_fixture/verification/historical-archive/README.md"

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 7 repository-local documentation links.' ]

  printf '[broken](missing-in-openspec.md)\n' \
    >>"$frost_fixture/openspec/changes/demo/specs/alpha/spec.md"
  printf '[broken-csv](missing-csv.md)\n' \
    >>"$frost_fixture/verification/crate-standards-validation/README.md"
  printf '[broken-int](missing-int.md)\n' \
    >>"$frost_fixture/verification/integer-optimizations/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'openspec/changes/demo/specs/alpha/spec.md: missing missing-in-openspec.md'* ]]
  [[ "$output" == *'verification/crate-standards-validation/README.md: missing missing-csv.md'* ]]
  [[ "$output" == *'verification/integer-optimizations/README.md: missing missing-int.md'* ]]
}

@test "validates GFM heading slugs, formatting stripping, duplicate suffixes, and explicit HTML anchors" {
  cat >"$frost_fixture/docs/target.md" <<'MD'
---
id: demo
# comment in front matter must not become a heading
---

# Top Heading

## Catalog schema `frost-verification-catalog/1`

## Feature `jiff-0_2` and _italic_ **bold** [link](other.md)

## Notes

## Notes

## Notes

<a id="custom-id"></a>
<a name="legacy-anchor"></a>
Inline code `<a id="not-an-anchor"></a>` must not register an anchor.
MD
  touch "$frost_fixture/docs/other.md"
  cat >"$frost_fixture/README.md" <<'MD'
- [top](docs/target.md#top-heading)
- [code](docs/target.md#catalog-schema-frost-verification-catalog1)
- [fmt](docs/target.md#feature-jiff-0_2-and-italic-bold-link)
- [dup0](docs/target.md#notes)
- [dup1](docs/target.md#notes-1)
- [dup2](docs/target.md#notes-2)
- [html-id](docs/target.md#custom-id)
- [html-name](docs/target.md#legacy-anchor)
- [self](#self-section)

## Self section
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 10 repository-local documentation links.' ]

  # Missing duplicate suffix (-3) and inline-code fake HTML anchor must fail.
  printf '%s\n' '[bad-dup](docs/target.md#notes-3)' \
    '[fake-html](docs/target.md#not-an-anchor)' \
    '[frontmatter](docs/target.md#comment-in-front-matter-must-not-become-a-heading)' \
    >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing anchor docs/target.md#notes-3'* ]]
  [[ "$output" == *'README.md: missing anchor docs/target.md#not-an-anchor'* ]]
  [[ "$output" == *'README.md: missing anchor docs/target.md#comment-in-front-matter-must-not-become-a-heading'* ]]
}

@test "skips fenced code blocks for both links and heading anchors" {
  cat >"$frost_fixture/docs/code.md" <<'MD'
# Real Heading

```bash
# Fake Heading Inside Backtick Fence
# [broken](missing.md)
```

~~~markdown
## Fake Heading Inside Tilde Fence
<a id="fenced-anchor"></a>
[also-broken](missing2.md)
~~~
MD
  printf '[real](docs/code.md#real-heading)\n' >"$frost_fixture/README.md"

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 repository-local documentation links.' ]

  printf '%s\n' '[f1](docs/code.md#fake-heading-inside-backtick-fence)' \
    '[f2](docs/code.md#fake-heading-inside-tilde-fence)' \
    '[f3](docs/code.md#fenced-anchor)' >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing anchor docs/code.md#fake-heading-inside-backtick-fence'* ]]
  [[ "$output" == *'README.md: missing anchor docs/code.md#fake-heading-inside-tilde-fence'* ]]
  [[ "$output" == *'README.md: missing anchor docs/code.md#fenced-anchor'* ]]
}

@test "ignores fragments on non-Markdown files and rejects encoded NUL in anchors" {
  mkdir -p "$frost_fixture/src"
  printf 'pub fn f() {}\n' >"$frost_fixture/src/lib.rs"
  printf '# Valid\n[code](src/lib.rs#L1-L1)\n[ok](#valid)\n' >"$frost_fixture/README.md"

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 repository-local documentation links.' ]

  printf '[nul](#valid%%00bad)\n' >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid NUL in anchor #valid%00bad'* ]]
}

@test "preserves Rust generic parameters inside inline code headings while stripping prose HTML tags" {
  cat >"$frost_fixture/docs/generics.md" <<'MD'
# `Frozen<B>`

### 2.3 `BimapEngine<LS, RS>` (`frost-core`)

## Title <span id="span-anchor">Tag</span>
MD
  cat >"$frost_fixture/README.md" <<'MD'
- [frozen](docs/generics.md#frozenb)
- [bimap](docs/generics.md#23-bimapenginels-rs-frost-core)
- [prose-html](docs/generics.md#title-tag)
- [span-id](docs/generics.md#span-anchor)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 4 repository-local documentation links.' ]

  printf '[wrong](docs/generics.md#frozen)\n' >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing anchor docs/generics.md#frozen'* ]]
}

@test "checks titled inline links and Setext headings while ignoring thematic breaks" {
  cat >"$frost_fixture/docs/setext.md" <<'MD'
Setext Top Heading
==================

Setext Sub Heading
------------------

Normal line before break.

---
MD
  cat >"$frost_fixture/README.md" <<'MD'
- [titled-double](docs/setext.md#setext-top-heading "Double title")
- [titled-single](docs/setext.md#setext-sub-heading 'Single title')
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 repository-local documentation links.' ]

  printf '%s\n' \
    '[missing-titled](docs/absent.md "Broken titled link")' \
    '[not-a-heading](docs/setext.md#normal-line-before-break)' \
    >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing docs/absent.md'* ]]
  [[ "$output" == *'README.md: missing anchor docs/setext.md#normal-line-before-break'* ]]
}

@test "rejects host-absolute links, ../ repo-root escapes, and escaping symlinks (M11, M12)" {
  local outside="$BATS_TEST_TMPDIR/outside.md"
  local outside_dir="$BATS_TEST_TMPDIR/outside-dir"
  mkdir -p "$outside_dir" "$frost_fixture/crates/member/docs"
  printf '# Outside\n' >"$outside"
  printf '# Secret\n' >"$outside_dir/secret.md"
  printf '# In Repo Target\n' >"$frost_fixture/crates/member/docs/in-repo.md"
  ln -s "$outside" "$frost_fixture/docs/escape-link.md"
  ln -s "$outside_dir" "$frost_fixture/docs/escape-dir"
  ln -s ../crates/member/docs "$frost_fixture/docs/in-repo-dir"

  # Valid leading-/ repo-root links and in-repo directory symlinks pass.
  printf '# Root Target\n' >"$frost_fixture/docs/target.md"
  printf '%s\n' \
    '[root-link](/docs/target.md#root-target)' \
    '[in-repo-symlink](in-repo-dir/in-repo.md#in-repo-target)' \
    >"$frost_fixture/docs/valid.md"
  printf '[nested-root-link](/docs/target.md#root-target)\n' \
    >"$frost_fixture/crates/member/docs/nested.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 3 repository-local documentation links.' ]

  # Host-absolute file, missing root link, existing/missing ../ escapes,
  # leaf symlink escape, and intermediate directory symlink escape all fail cleanly.
  printf '%s\n' \
    "[abs]($outside)" \
    '[missing-root](/docs/does-not-exist.md)' \
    '[parent-escape](../../outside.md)' \
    '[missing-parent-escape](../../nonexistent-outside.md)' \
    '[root-escape](/../outside.md)' \
    '[symlink-escape](escape-link.md)' \
    '[dir-symlink-escape](escape-dir/secret.md)' \
    >"$frost_fixture/docs/guide.md"

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *"docs/guide.md: absolute link outside repository root $outside"* ]]
  [[ "$output" == *'docs/guide.md: missing /docs/does-not-exist.md'* ]]
  [[ "$output" == *'docs/guide.md: link escapes repository root ../../outside.md'* ]]
  [[ "$output" == *'docs/guide.md: link escapes repository root ../../nonexistent-outside.md'* ]]
  [[ "$output" == *'docs/guide.md: link escapes repository root /../outside.md'* ]]
  [[ "$output" == *'docs/guide.md: link escapes repository root escape-link.md'* ]]
  [[ "$output" == *'docs/guide.md: link escapes repository root escape-dir/secret.md'* ]]
}

@test "accumulates multiline Setext heading paragraphs and rejects last-line-only slugs (M10)" {
  cat >"$frost_fixture/docs/multiline-setext.md" <<'MD'
Long
title
=====

First
Second
------
MD
  cat >"$frost_fixture/README.md" <<'MD'
- [full-h1](docs/multiline-setext.md#long-title)
- [full-h2](docs/multiline-setext.md#first-second)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 repository-local documentation links.' ]

  printf '%s\n' \
    '[tail-only-h1](docs/multiline-setext.md#title)' \
    '[tail-only-h2](docs/multiline-setext.md#second)' \
    >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing anchor docs/multiline-setext.md#title'* ]]
  [[ "$output" == *'README.md: missing anchor docs/multiline-setext.md#second'* ]]
}

@test "strips HTML comments before extracting explicit HTML anchors and handles comment-embedded fences (M17)" {
  cat >"$frost_fixture/docs/comments.md" <<'MD'
<!-- <a id="invisible"></a> --> <a id="visible"></a>

<!--
<a id="multiline-invisible"></a>
```
## Hidden Heading
-->

## After Comment Fence
MD
  cat >"$frost_fixture/README.md" <<'MD'
- [visible](docs/comments.md#visible)
- [after](docs/comments.md#after-comment-fence)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 repository-local documentation links.' ]

  printf '%s\n' \
    '[hidden-inline](docs/comments.md#invisible)' \
    '[hidden-multiline](docs/comments.md#multiline-invisible)' \
    '[hidden-heading](docs/comments.md#hidden-heading)' \
    >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing anchor docs/comments.md#invisible'* ]]
  [[ "$output" == *'README.md: missing anchor docs/comments.md#multiline-invisible'* ]]
  [[ "$output" == *'README.md: missing anchor docs/comments.md#hidden-heading'* ]]
}

@test "validates inline Markdown links with balanced nested brackets in labels (M4)" {
  cat >"$frost_fixture/docs/existing.md" <<'MD'
# Nested Heading
MD
  cat >"$frost_fixture/README.md" <<'MD'
- [foo [bar] baz](docs/existing.md)
- [a[b[c]]](docs/existing.md#nested-heading)
- Half-open [0, 1) and [`[lo, hi)`](docs/existing.md)
- [multiline [nested]
  label](docs/existing.md)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 4 repository-local documentation links.' ]

  cat >>"$frost_fixture/README.md" <<'MD'
- [array[index]](docs/missing.md)
- [foo [bar] baz](docs/missing-two.md "Broken title")
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'README.md: missing docs/missing.md'* ]]
  [[ "$output" == *'README.md: missing docs/missing-two.md'* ]]
}
