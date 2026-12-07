#!/usr/bin/env bats

setup() {
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/check-doc-meta.sh"
  frost_fixture="$BATS_TEST_TMPDIR/doc meta fixture"
  mkdir -p \
    "$frost_fixture/docs/maintainers" \
    "$frost_fixture/docs/design/adr" \
    "$frost_fixture/docs/design/algebra" \
    "$frost_fixture/docs/design/proposals" \
    "$frost_fixture/docs/research/templates" \
    "$frost_fixture/docs/research/reports" \
    "$frost_fixture/crates/frost-demo/docs" \
    "$frost_fixture/openspec/changes/demo/specs/alpha" \
    "$frost_fixture/openspec/specs/beta"

  printf '# Agent rules\n' >"$frost_fixture/docs/maintainers/agent-rules.md"
  ln -sf docs/maintainers/agent-rules.md "$frost_fixture/AGENTS.md"
  printf '# README\n' >"$frost_fixture/README.md"
  printf '# CRATES\n' >"$frost_fixture/CRATES.md"
  printf '# Changelog\nHistorical frost-collections-core note.\n' >"$frost_fixture/CHANGELOG.md"
  printf '# Decisions\nHistorical docs/reviews/note.md note.\n' >"$frost_fixture/docs/design/decisions.md"
  printf '# Report\nHistorical frost-collections-integer note.\n' >"$frost_fixture/docs/research/reports/old.md"
  printf '# ADR Template\n' >"$frost_fixture/docs/design/adr/TEMPLATE.md"
  printf '# Proposal Template\n' >"$frost_fixture/docs/design/proposals/TEMPLATE.md"
  printf '# Demo guide\n' >"$frost_fixture/crates/frost-demo/docs/guide.md"
  printf '# Algebra chapter\n' >"$frost_fixture/docs/design/algebra/sets.md"
  printf '# Alpha spec\nLinks @spec:beta and @spec:<capability> placeholder.\n' \
    >"$frost_fixture/openspec/changes/demo/specs/alpha/spec.md"
  printf '# Beta spec\nLinks @spec:alpha.\n' \
    >"$frost_fixture/openspec/specs/beta/spec.md"

  cat >"$frost_fixture/docs/README.md" <<'MD'
# Docs Index
- [Agent rules](../AGENTS.md)
- [Decisions](design/decisions.md)
- [Report](research/reports/old.md)
- [Demo guide](../crates/frost-demo/docs/guide.md)
- [Algebra](design/algebra/README.md)
MD
  cat >"$frost_fixture/docs/design/algebra/README.md" <<'MD'
# Algebra Index
- [Sets](sets.md)
MD

  cat >"$frost_fixture/docs/maintainers/rules.json" <<'JSON'
{
  "schema": "frost-maintainer-rule-links/v1",
  "entry": {
    "path": "AGENTS.md",
    "kind": "git-symlink",
    "target": "docs/maintainers/agent-rules.md"
  },
  "authority": [
    { "path": "CRATES.md", "scope": "layout" }
  ],
  "companions": [],
  "doc_authority": {
    "schema": "frost-doc-authority/v1",
    "sources_of_truth": [
      { "domain": "layout", "canonical": "CRATES.md", "companions": [] }
    ],
    "templates": {
      "adr": "docs/design/adr/TEMPLATE.md",
      "proposal": "docs/design/proposals/TEMPLATE.md",
      "research_dir": "docs/research/templates/"
    },
    "front_matter": {
      "required_keys": ["id", "kind", "status", "owner_crate", "updated"],
      "optional_keys": ["superseded_by"],
      "kinds": ["contract", "adr", "proposal", "spec", "research", "guide", "archive"],
      "statuses": ["draft", "proposed", "active", "partial", "superseded", "historical"]
    },
    "openspec": {
      "scan_root": "openspec",
      "spec_roots": ["openspec/changes/*/specs", "openspec/specs"],
      "receipt_schema": "frost-receipt/v1",
      "receipt_glob": "openspec/changes/*/evidence/receipts/*/*.json"
    },
    "indexing": {
      "index_files": ["docs/README.md", "docs/design/algebra/README.md"],
      "required_roots": ["docs", "crates/*/docs"],
      "exclude_basenames": ["README.md", "TEMPLATE.md"],
      "symlink_aliases": [
        { "link_path": "AGENTS.md", "target_path": "docs/maintainers/agent-rules.md" }
      ]
    },
    "forbidden_patterns": {
      "stale_pre_f1a_crates": [
        "frost-collections-core",
        "frost-collections-integer",
        "frost-collections-concurrent",
        "frost-collections-test-support"
      ],
      "dead_review_paths": ["docs/reviews/"],
      "scan_roots": ["docs", "crates/*/docs", "openspec"],
      "scan_root_files": ["README.md"],
      "historical_allowlist_paths": ["CHANGELOG.md", "docs/design/decisions.md"],
      "historical_allowlist_prefixes": ["docs/research/reports/"],
      "historical_allowlist_basenames": ["CHANGELOG.md"]
    }
  }
}
JSON
}

@test "passes on valid rules.json, resolved @spec refs, allowlisted history, and indexed docs" {
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [[ "$output" == *'Verified doc metadata:'* ]]
}

@test "rejects unresolved @spec references in openspec" {
  printf 'Broken @spec:missing-cap reference.\n' \
    >>"$frost_fixture/openspec/changes/demo/specs/alpha/spec.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'openspec/changes/demo/specs/alpha/spec.md:3: unresolved @spec:missing-cap'* ]]
}

@test "rejects stale pre-Layout F1a crate names and dead docs/reviews refs in active docs" {
  printf 'Stale frost-collections-core ref.\n' >>"$frost_fixture/crates/frost-demo/docs/guide.md"
  printf 'Dead docs/reviews/old.md ref.\n' >>"$frost_fixture/README.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md:2: forbidden active reference "frost-collections-core"'* ]]
  [[ "$output" == *'README.md:2: forbidden active reference "docs/reviews/"'* ]]
}

@test "rejects unindexed maintained docs under docs/ and crates/*/docs/" {
  printf '# Orphan doc\n' >"$frost_fixture/docs/design/orphan.md"
  printf '# Crate orphan\n' >"$frost_fixture/crates/frost-demo/docs/orphan.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/design/orphan.md: unindexed maintained document'* ]]
  [[ "$output" == *'crates/frost-demo/docs/orphan.md: unindexed maintained document'* ]]
}

@test "rejects missing declared paths in rules.json and missing jq binary" {
  rm "$frost_fixture/docs/design/adr/TEMPLATE.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/maintainers/rules.json: missing declared path docs/design/adr/TEMPLATE.md'* ]]

  JQ="$BATS_TEST_TMPDIR/no-such-jq" run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 2 ]
}

@test "fails loudly on incomplete rules.json schema or missing openspec scan_root" {
  cp "$frost_fixture/docs/maintainers/rules.json" "$BATS_TEST_TMPDIR/rules-orig.json"
  jq '.doc_authority.forbidden_patterns.stale_pre_f1a_crates = []' \
    "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-empty.json"
  mv "$BATS_TEST_TMPDIR/rules-empty.json" "$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]

  # Restore valid rules.json and delete openspec directory.
  cp "$BATS_TEST_TMPDIR/rules-orig.json" "$frost_fixture/docs/maintainers/rules.json"
  rm -rf "$frost_fixture/openspec"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'openspec.scan_root directory does not exist'* ]]
}

@test "ignores links inside HTML comments and fenced code blocks in index files" {
  printf '# Hidden doc\n' >"$frost_fixture/docs/design/hidden-comment.md"
  printf '# Fenced doc\n' >"$frost_fixture/docs/design/hidden-fence.md"
  cat >>"$frost_fixture/docs/README.md" <<'MD'

<!--
- [Hidden comment](design/hidden-comment.md)
-->

```markdown
- [Hidden fence](design/hidden-fence.md)
```
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/design/hidden-comment.md: unindexed maintained document'* ]]
  [[ "$output" == *'docs/design/hidden-fence.md: unindexed maintained document'* ]]
}

@test "validates YAML front-matter kind/status enums and required keys on unified-schema docs" {
  cat >"$frost_fixture/docs/design/adr/TEMPLATE.md" <<'MD'
---
id: FROST-DOC-ADR-0001
kind: adr
status: draft # inline comment allowed
owner_crate: workspace
updated: 2026-12-07
---
# ADR Template
MD
  cat >"$frost_fixture/docs/design/algebra/sets.md" <<'MD'
---
id: FROST-ALG-SETS
status: proposed-contract
updated: 2026-12-07
---
# Sets
MD
  cat >"$frost_fixture/docs/research/reports/old.md" <<'MD'
---
id: frost-research-report-old
kind: report
---
# Report
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [[ "$output" == *'3 front-matter docs.'* ]]

  # Invalid kind and status must fail loudly.
  cat >"$frost_fixture/docs/design/adr/TEMPLATE.md" <<'MD'
---
id: FROST-DOC-ADR-0001
kind: bogus-kind
status: bogus-status
owner_crate: workspace
---
# Broken Template
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/design/adr/TEMPLATE.md: invalid front-matter kind "bogus-kind"'* ]]
  [[ "$output" == *'docs/design/adr/TEMPLATE.md: invalid front-matter status "bogus-status"'* ]]
  [[ "$output" == *'docs/design/adr/TEMPLATE.md: missing required front-matter key "updated"'* ]]
}

@test "enforces unified 6-key YAML front matter and unique IDs across enforce_roots" {
  mkdir -p "$frost_fixture/openspec/changes/demo/evidence/research"
  jq '
    .doc_authority.front_matter.required_keys = ["id", "kind", "status", "owner_crate", "superseded_by", "updated"]
    | .doc_authority.front_matter.optional_keys = []
    | .doc_authority.front_matter.enforce_roots = ["docs", "crates/*/docs", "openspec/changes/*/evidence/research"]
    | .doc_authority.front_matter.exclude_basenames = ["TEMPLATE.md"]
    | .doc_authority.front_matter.exclude_prefixes = ["docs/research/templates/"]
  ' "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-enforce.json"
  mv "$BATS_TEST_TMPDIR/rules-enforce.json" "$frost_fixture/docs/maintainers/rules.json"

  # Excluded template without front matter must be ignored under enforce_roots.
  printf '# Research Template\n' >"$frost_fixture/docs/research/templates/sample.md"

  write_fm() {
    local target=$1 doc_id=$2 kind=$3 status=$4 owner=$5 body=$6
    cat >"$target" <<MD
---
id: $doc_id
kind: $kind
status: $status
owner_crate: $owner
superseded_by: null
updated: 2026-12-07
---
$body
MD
  }

  write_fm "$frost_fixture/docs/README.md" FROST-TEST-INDEX guide active workspace \
    $'# Docs Index\n- [Agent rules](../AGENTS.md)\n- [Decisions](design/decisions.md)\n- [Report](research/reports/old.md)\n- [Demo guide](../crates/frost-demo/docs/guide.md)\n- [Algebra](design/algebra/README.md)\n- [Research Template](research/templates/sample.md)'
  write_fm "$frost_fixture/docs/maintainers/agent-rules.md" FROST-TEST-RULES contract active workspace '# Agent rules'
  write_fm "$frost_fixture/docs/design/decisions.md" FROST-TEST-DECISIONS adr active workspace $'# Decisions\nHistorical docs/reviews/note.md note.'
  write_fm "$frost_fixture/docs/design/algebra/README.md" FROST-TEST-ALG-INDEX spec active workspace $'# Algebra Index\n- [Sets](sets.md)'
  write_fm "$frost_fixture/docs/design/algebra/sets.md" FROST-TEST-ALG-SETS spec proposed workspace '# Algebra chapter'
  write_fm "$frost_fixture/docs/research/reports/old.md" FROST-TEST-REPORT research historical workspace $'# Report\nHistorical frost-collections-integer note.'
  write_fm "$frost_fixture/crates/frost-demo/docs/guide.md" FROST-TEST-DEMO-GUIDE guide active frost-demo '# Demo guide'
  write_fm "$frost_fixture/openspec/changes/demo/evidence/research/study.md" FROST-TEST-STUDY research active workspace '# Research synthesis'

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [[ "$output" == *'8 front-matter docs.'* ]]

  # Missing front matter on an enforced doc must fail loudly.
  printf '# Demo guide without front matter\n' >"$frost_fixture/crates/frost-demo/docs/guide.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: missing required YAML front matter'* ]]

  # Missing 6th key (superseded_by) and legacy status must fail under enforce_roots.
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: FROST-TEST-DEMO-GUIDE
kind: guide
status: approved
owner_crate: frost-demo
updated: 2026-12-07
---
# Demo guide
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: invalid front-matter status "approved"'* ]]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: missing required front-matter key "superseded_by"'* ]]

  # Duplicate ID across enforce_roots must fail loudly.
  write_fm "$frost_fixture/crates/frost-demo/docs/guide.md" FROST-TEST-STUDY guide active frost-demo '# Demo guide'
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'duplicate front-matter id "FROST-TEST-STUDY"'* ]]
}

@test "fails loudly on invalid enforce_roots schema or per-pattern unmatched enforce_roots (H3)" {
  cp "$frost_fixture/docs/maintainers/rules.json" "$BATS_TEST_TMPDIR/rules-orig.json"

  jq '.doc_authority.front_matter.enforce_roots = []' \
    "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-empty-enforce.json"
  mv "$BATS_TEST_TMPDIR/rules-empty-enforce.json" "$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]

  # All-missing root pattern fails loudly.
  cp "$BATS_TEST_TMPDIR/rules-orig.json" "$frost_fixture/docs/maintainers/rules.json"
  jq '.doc_authority.front_matter.enforce_roots = ["no-such-dir"]' \
    "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-missing-enforce.json"
  mv "$BATS_TEST_TMPDIR/rules-missing-enforce.json" "$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'front_matter.enforce_roots pattern "no-such-dir" matched no directories'* ]]

  # Mixed valid + broken root pattern must fail closed per pattern (not masked by valid roots).
  mkdir -p "$frost_fixture/empty-root"
  cp "$BATS_TEST_TMPDIR/rules-orig.json" "$frost_fixture/docs/maintainers/rules.json"
  jq '.doc_authority.front_matter.enforce_roots = ["docs", "crates/*/dos", "empty-root"]' \
    "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-mixed-enforce.json"
  mv "$BATS_TEST_TMPDIR/rules-mixed-enforce.json" "$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'front_matter.enforce_roots pattern "crates/*/dos" matched no directories'* ]]
  [[ "$output" == *'front_matter.enforce_roots pattern "empty-root" matched no maintained markdown files'* ]]
}

@test "rejects an existing openspec.scan_root directory containing zero markdown files (H5)" {
  mkdir -p "$frost_fixture/empty-openspec"
  jq '.doc_authority.openspec.scan_root = "empty-openspec"' \
    "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-empty-scan.json"
  mv "$BATS_TEST_TMPDIR/rules-empty-scan.json" "$frost_fixture/docs/maintainers/rules.json"

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'openspec.scan_root "empty-openspec" matched no markdown files'* ]]
}

@test "rejects duplicate top-level YAML keys and quoted or escaped scalar IDs (H6)" {
  # Same-file duplicate id and status keys must fail even if the last id is unique.
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: FROST-DUP-FIRST
id: FROST-DUP-SECOND
kind: guide
status: active
status: draft
owner_crate: frost-demo
superseded_by: null
updated: 2026-12-07
---
# Demo guide
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: duplicate front-matter key "id"'* ]]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: duplicate front-matter key "status"'* ]]

  # Quoted/YAML-escaped IDs (e.g., "FROST-\x41") must fail plain-scalar validation.
  cat >"$frost_fixture/docs/design/algebra/sets.md" <<'MD'
---
id: FROST-A
kind: spec
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-07
---
# Sets
MD
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: "FROST-\x41"
kind: guide
status: active
owner_crate: frost-demo
superseded_by: null
updated: 2026-12-07
---
# Demo guide
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: invalid front-matter id ""FROST-\x41""'* ]]

  # Literal cross-file duplicate control still fails.
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: FROST-A
kind: guide
status: active
owner_crate: frost-demo
superseded_by: null
updated: 2026-12-07
---
# Demo guide
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'duplicate front-matter id "FROST-A"'* ]]
}

@test "validates owner_crate allowlist, YYYY-MM-DD dates, and superseded_by repo file resolution (M7)" {
  jq '
    .doc_authority.front_matter.required_keys = ["id", "kind", "status", "owner_crate", "superseded_by", "updated"]
    | .doc_authority.front_matter.allowed_owner_crates = ["workspace", "frost-demo"]
  ' "$frost_fixture/docs/maintainers/rules.json" >"$BATS_TEST_TMPDIR/rules-m7.json"
  mv "$BATS_TEST_TMPDIR/rules-m7.json" "$frost_fixture/docs/maintainers/rules.json"

  # Valid partial with existing superseded_by target and valid superseded with existing target pass.
  cat >"$frost_fixture/docs/design/algebra/sets.md" <<'MD'
---
id: FROST-M7-PARTIAL
kind: spec
status: partial
owner_crate: workspace
superseded_by: docs/design/decisions.md
updated: 2026-12-07
---
# Sets
MD
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: FROST-M7-SUPERSEDED
kind: guide
status: superseded
owner_crate: frost-demo
superseded_by: docs/design/decisions.md
updated: 2024-02-29
---
# Guide
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]

  # Unknown owner_crate, non-leap invalid date, superseded with null, and partial with missing file all fail.
  cat >"$frost_fixture/crates/frost-demo/docs/guide.md" <<'MD'
---
id: FROST-M7-BAD-SUPERSEDED
kind: guide
status: superseded
owner_crate: unknown-crate
superseded_by: null
updated: 2026-02-29
---
# Guide
MD
  cat >"$frost_fixture/docs/design/algebra/sets.md" <<'MD'
---
id: FROST-M7-BAD-PARTIAL
kind: spec
status: partial
owner_crate: workspace
superseded_by: docs/design/does-not-exist.md
updated: 2026/12/07
---
# Sets
MD
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: invalid front-matter owner_crate "unknown-crate"'* ]]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: invalid front-matter updated date "2026-02-29"'* ]]
  [[ "$output" == *'crates/frost-demo/docs/guide.md: front-matter status "superseded" requires non-null superseded_by'* ]]
  [[ "$output" == *'docs/design/algebra/sets.md: invalid front-matter updated date "2026/12/07"'* ]]
  [[ "$output" == *'docs/design/algebra/sets.md: front-matter superseded_by target does not exist as a repo file: docs/design/does-not-exist.md'* ]]
}

@test "handles fences inside multiline HTML comments and literal comments inside fences in index files (M9)" {
  printf '# Visible After Comment Fence\n' >"$frost_fixture/docs/design/visible-after-comment.md"
  printf '# Visible After Fenced Comment\n' >"$frost_fixture/docs/design/visible-after-fence.md"
  printf '# Root Linked Doc\n' >"$frost_fixture/docs/design/root-linked.md"
  cat >>"$frost_fixture/docs/README.md" <<'MD'

<!--
```
still inside HTML comment, must NOT open a fence
-->
- [Visible after comment fence](design/visible-after-comment.md)

```markdown
<!-- literal comment start inside real fence must NOT hide following links
```
- [Visible after fenced comment](design/visible-after-fence.md)
- [Root linked](/docs/design/root-linked.md)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [[ "$output" == *'Verified doc metadata:'* ]]
}

@test "validates the shipped docs/maintainers/rules.json policy and live repository corpus (M18)" {
  local repo_root="$BATS_TEST_DIRNAME/../.."
  local shipped_rules="$repo_root/docs/maintainers/rules.json"
  [ -f "$shipped_rules" ]

  jq -e '
    (.doc_authority.front_matter.required_keys == ["id", "kind", "status", "owner_crate", "superseded_by", "updated"])
    and (.doc_authority.front_matter.enforce_roots | index("docs") != null)
    and (.doc_authority.front_matter.enforce_roots | index("crates/*/docs") != null)
    and (.doc_authority.front_matter.enforce_roots | index("openspec/changes/*/design") != null)
    and (.doc_authority.front_matter.enforce_roots | index("openspec/changes/*/evidence/research") != null)
    and (.doc_authority.front_matter.allowed_owner_crates | index("workspace") != null)
    and (.doc_authority.front_matter.allowed_owner_crates | index("frost-collections") != null)
    and (.doc_authority.front_matter.allowed_owner_crates | index("frost-interval") != null)
    and (.doc_authority.front_matter.statuses | index("partial") != null)
    and (.doc_authority.front_matter.statuses | index("superseded") != null)
  ' "$shipped_rules" >/dev/null

  run "$frost_bash" "$frost_script" "$repo_root"
  [ "$status" -eq 0 ]
  [[ "$output" == *'Verified doc metadata:'* ]]
}

@test "rejects missing or empty historical_allowlist_prefixes entries (M1)" {
  cp "$frost_fixture/docs/maintainers/rules.json" "$BATS_TEST_TMPDIR/rules-m1.json"

  jq '.doc_authority.forbidden_patterns.historical_allowlist_prefixes += ["docs/design/nonexistent-prefix/"]' \
    "$BATS_TEST_TMPDIR/rules-m1.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/maintainers/rules.json: historical_allowlist_prefixes entry does not exist: docs/design/nonexistent-prefix/'* ]]

  mkdir -p "$frost_fixture/docs/empty-history"
  jq '.doc_authority.forbidden_patterns.historical_allowlist_prefixes += ["docs/empty-history/"]' \
    "$BATS_TEST_TMPDIR/rules-m1.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/maintainers/rules.json: historical_allowlist_prefixes entry has no existing descendants: docs/empty-history/'* ]]
}

@test "rejects missing, empty, or malformed sources_of_truth in rules.json (M2)" {
  cp "$frost_fixture/docs/maintainers/rules.json" "$BATS_TEST_TMPDIR/rules-m2.json"

  jq 'del(.doc_authority.sources_of_truth)' \
    "$BATS_TEST_TMPDIR/rules-m2.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]

  jq '.doc_authority.sources_of_truth = []' \
    "$BATS_TEST_TMPDIR/rules-m2.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]

  jq '.doc_authority.sources_of_truth = [{"domain": "layout", "canonical": ""}]' \
    "$BATS_TEST_TMPDIR/rules-m2.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]

  jq '.doc_authority.sources_of_truth = [{"domain": "layout", "canonical": "CRATES.md", "companions": "not-an-array"}]' \
    "$BATS_TEST_TMPDIR/rules-m2.json" >"$frost_fixture/docs/maintainers/rules.json"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid or incomplete doc_authority schema'* ]]
}

@test "rejects symlink aliases redirected to a different in-tree file or non-symlink (M3)" {
  # Redirect AGENTS.md to a different valid in-tree document.
  ln -sf docs/design/decisions.md "$frost_fixture/AGENTS.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/maintainers/rules.json: symlink alias AGENTS.md resolves to docs/design/decisions.md (expected docs/maintainers/agent-rules.md)'* ]]
  [[ "$output" == *'docs/maintainers/agent-rules.md: unindexed maintained document'* ]]

  # Replacing the symlink with a regular file must also fail without crediting coverage.
  rm -f -- "$frost_fixture/AGENTS.md"
  printf '# Plain file copy\n' >"$frost_fixture/AGENTS.md"
  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/maintainers/rules.json: symlink alias AGENTS.md is not a symlink (expected target docs/maintainers/agent-rules.md)'* ]]
  [[ "$output" == *'docs/maintainers/agent-rules.md: unindexed maintained document'* ]]
}

@test "extracts balanced nested-bracket inline Markdown links in index files (M4)" {
  printf '# Nested Bracket Doc\n' >"$frost_fixture/docs/design/nested-indexed.md"
  cat >>"$frost_fixture/docs/README.md" <<'MD'
- [foo [bar] baz](design/nested-indexed.md)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 0 ]
  [[ "$output" == *'Verified doc metadata:'* ]]

  # A broken nested-bracket link does not credit a separate unindexed document.
  printf '# Unindexed Doc\n' >"$frost_fixture/docs/design/unindexed-nested.md"
  cat >>"$frost_fixture/docs/README.md" <<'MD'
- [array[index]](design/missing.md)
MD

  run "$frost_bash" "$frost_script" "$frost_fixture"
  [ "$status" -eq 1 ]
  [[ "$output" == *'docs/design/unindexed-nested.md: unindexed maintained document'* ]]
}
