#!/usr/bin/env bats

setup() {
  unset FROST_RECEIPT_BASE_REF
  frost_bash=${FROST_TEST_BASH:-bash}
  frost_script="$BATS_TEST_DIRNAME/../../scripts/phase-receipt.sh"
  frost_repo="$BATS_TEST_TMPDIR/receipt repo"
  mkdir -p "$frost_repo/openspec/changes/demo-change/evidence"
  git -C "$frost_repo" init -q
  git -C "$frost_repo" config user.name 'Frost Test'
  git -C "$frost_repo" config user.email 'frost-test@example.invalid'
  printf 'initial\n' >"$frost_repo/README.md"
  git -C "$frost_repo" add README.md
  git -C "$frost_repo" commit -q -m 'initial commit'
  frost_head=$(git -C "$frost_repo" rev-parse HEAD)
  frost_sha7=${frost_head:0:7}
}

@test "writes an append-only frost-receipt/v1 JSON receipt and validates it" {
  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E2 \
    --round R1 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:00:00Z \
    --gate 'make check=0|all host checks' \
    --gate 'make doc-links=0' \
    --pending-ci 'make embedded' \
    --pending-ci 'make miri'
  [ "$status" -eq 0 ]
  [ "$output" = "openspec/changes/demo-change/evidence/receipts/E2/$frost_sha7.json" ]

  local receipt="$frost_repo/$output"
  [ -f "$receipt" ]
  jq -e --arg sha "$frost_head" '
    .schema == "frost-receipt/v1"
    and .change == "demo-change"
    and .phase == "E2"
    and .round == "R1"
    and .tested_commit == $sha
    and .captured_at == "2026-12-07T12:00:00Z"
    and .host == "aarch64-apple-darwin"
    and .rustc == "1.99.1"
    and (.gates | length == 2)
    and (.gates[0].target == "make check" and .gates[0].exit == 0 and .gates[0].summary == "all host checks")
    and (.pending_ci == ["make embedded", "make miri"])
  ' "$receipt"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 frost-receipt/v1 receipt.' ]

  # Append-only: second write for the same commit must fail without clobbering.
  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E2 \
    --round R2 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:05:00Z \
    --gate 'make check=0'
  [ "$status" -eq 1 ]
  [[ "$output" == *'receipt already exists (append-only)'* ]]
  jq -e '.round == "R1"' "$receipt"
}

@test "rejects empty gates without locking the append-only slot and validates per-gate tested_commit" {
  # Writing with zero gates must fail (exit 2) and leave no receipt behind.
  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E2 \
    --round R1 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:00:00Z
  [ "$status" -eq 2 ]
  [[ "$output" == *'at least one gate is required'* ]]
  [ ! -e "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$frost_sha7.json" ]

  # A follow-up commit can record a carried-forward gate citing the ancestor commit.
  printf 'second\n' >"$frost_repo/second.txt"
  git -C "$frost_repo" add second.txt
  git -C "$frost_repo" commit -q -m 'second commit'
  local head2 sha2_7
  head2=$(git -C "$frost_repo" rev-parse HEAD)
  sha2_7=${head2:0:7}

  RECEIPT_GATES_JSON="[{\"target\":\"make check\",\"exit\":0},{\"target\":\"make bounded\",\"exit\":0,\"tested_commit\":\"$frost_sha7\"}]" \
    run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E2 \
    --round R1 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:10:00Z
  [ "$status" -eq 0 ]
  [ "$output" = "openspec/changes/demo-change/evidence/receipts/E2/$sha2_7.json" ]

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 frost-receipt/v1 receipt.' ]

  # Create a side-branch commit and verify per-gate non-ancestor tested_commit fails check.
  git -C "$frost_repo" checkout -q -b side-gate
  printf 'side-gate\n' >"$frost_repo/side-gate.txt"
  git -C "$frost_repo" add side-gate.txt
  git -C "$frost_repo" commit -q -m 'side gate commit'
  local side_gate_sha
  side_gate_sha=$(git -C "$frost_repo" rev-parse HEAD)
  git -C "$frost_repo" checkout -q -

  jq --arg gsha "${side_gate_sha:0:7}" '.gates[1].tested_commit = $gsha' \
    "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$sha2_7.json" \
    >"$BATS_TEST_TMPDIR/bad-gate.json"
  mv "$BATS_TEST_TMPDIR/bad-gate.json" \
    "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$sha2_7.json"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"gate tested_commit ${side_gate_sha:0:7} is not an ancestor of tested_commit $head2"* ]]
}

@test "write validates commit and gate ancestry before locking the append-only slot (H4, M15)" {
  # Commit B is a descendant of commit A (frost_head).
  printf 'second\n' >"$frost_repo/second.txt"
  git -C "$frost_repo" add second.txt
  git -C "$frost_repo" commit -q -m 'second commit'
  local head_b sha_b7
  head_b=$(git -C "$frost_repo" rev-parse HEAD)
  sha_b7=${head_b:0:7}

  # Side-branch commit not reachable from HEAD.
  git -C "$frost_repo" checkout -q -b side-only
  printf 'side\n' >"$frost_repo/side.txt"
  git -C "$frost_repo" add side.txt
  git -C "$frost_repo" commit -q -m 'side commit'
  local side_sha side_sha7
  side_sha=$(git -C "$frost_repo" rev-parse HEAD)
  side_sha7=${side_sha:0:7}
  git -C "$frost_repo" checkout -q -

  local slot_b="$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$sha_b7.json"
  local slot_a="$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$frost_sha7.json"
  local slot_side="$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$side_sha7.json"

  # 1. Unknown per-gate SHA must fail BEFORE locking the slot (H4).
  RECEIPT_GATES_JSON='[{"target":"make check","exit":0},{"target":"make bounded","exit":0,"tested_commit":"deadbee"}]' \
    run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" --change demo-change --phase E2 --round R1 \
    --host aarch64-apple-darwin --rustc 1.99.1 --captured-at 2026-12-07T12:00:00Z
  [ "$status" -eq 1 ]
  [[ "$output" == *'gate tested_commit deadbee does not exist in git history'* ]]
  [ ! -e "$slot_b" ]

  # 2. Non-ancestor top-level --commit must fail BEFORE locking the slot (H4).
  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" --change demo-change --phase E2 --round R1 --commit "$side_sha" \
    --host aarch64-apple-darwin --rustc 1.99.1 --captured-at 2026-12-07T12:01:00Z \
    --gate 'make check=0'
  [ "$status" -eq 1 ]
  [[ "$output" == *"tested_commit $side_sha is not an ancestor of HEAD"* ]]
  [ ! -e "$slot_side" ]

  # 3. Receipt at A citing descendant gate B (while HEAD is B) must fail write AND check (M15).
  RECEIPT_GATES_JSON="[{\"target\":\"make check\",\"exit\":0},{\"target\":\"make bounded\",\"exit\":0,\"tested_commit\":\"$sha_b7\"}]" \
    run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" --change demo-change --phase E2 --round R1 --commit "$frost_head" \
    --host aarch64-apple-darwin --rustc 1.99.1 --captured-at 2026-12-07T12:02:00Z
  [ "$status" -eq 1 ]
  [[ "$output" == *"gate tested_commit $sha_b7 is not an ancestor of tested_commit $frost_head"* ]]
  [ ! -e "$slot_a" ]

  # 4. Retry on the exact same slot_b with a valid ancestor gate SHA succeeds (slot was never locked).
  RECEIPT_GATES_JSON="[{\"target\":\"make check\",\"exit\":0},{\"target\":\"make bounded\",\"exit\":0,\"tested_commit\":\"$frost_sha7\"}]" \
    run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" --change demo-change --phase E2 --round R1 \
    --host aarch64-apple-darwin --rustc 1.99.1 --captured-at 2026-12-07T12:03:00Z
  [ "$status" -eq 0 ]
  [ -f "$slot_b" ]

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 frost-receipt/v1 receipt.' ]

  # Also confirm check rejects a handcrafted receipt at A citing descendant gate B.
  jq -n --arg sha "$frost_head" --arg gsha "$sha_b7" '{
    schema: "frost-receipt/v1",
    change: "demo-change",
    phase: "E2",
    round: "R1",
    tested_commit: $sha,
    captured_at: "2026-12-07T12:04:00Z",
    host: "aarch64-apple-darwin",
    rustc: "1.99.1",
    gates: [{target: "make check", exit: 0}, {target: "make bounded", exit: 0, tested_commit: $gsha}],
    pending_ci: []
  }' >"$slot_a"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"gate tested_commit $sha_b7 is not an ancestor of tested_commit $frost_head"* ]]
}

@test "check rejects extra path segments before evidence/receipts and below phase (M16)" {
  local extra_before="$frost_repo/openspec/changes/demo-change/extra/evidence/receipts/E2/$frost_sha7.json"
  local extra_below="$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/nested/$frost_sha7.json"
  mkdir -p "$(dirname "$extra_before")" "$(dirname "$extra_below")"

  jq -n --arg sha "$frost_head" '{
    schema: "frost-receipt/v1",
    change: "demo-change",
    phase: "E2",
    round: "R1",
    tested_commit: $sha,
    captured_at: "2026-12-07T12:00:00Z",
    host: "aarch64-apple-darwin",
    rustc: "1.99.1",
    gates: [{target: "make check", exit: 0}],
    pending_ci: []
  }' >"$extra_before"
  cp "$extra_before" "$extra_below"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"openspec/changes/demo-change/extra/evidence/receipts/E2/$frost_sha7.json: misplaced receipt"* ]]
  [[ "$output" == *"openspec/changes/demo-change/evidence/receipts/E2/nested/$frost_sha7.json: unexpected receipt path structure"* ]]
}

@test "check rejects non-ancestor tested_commit, wrong schema, empty gates, misplaced files, and bad phase dirs" {
  # Create a commit on a side branch that is not an ancestor of HEAD.
  git -C "$frost_repo" checkout -q -b side
  printf 'side\n' >"$frost_repo/side.txt"
  git -C "$frost_repo" add side.txt
  git -C "$frost_repo" commit -q -m 'side commit'
  local side_sha side_sha7
  side_sha=$(git -C "$frost_repo" rev-parse HEAD)
  side_sha7=${side_sha:0:7}
  git -C "$frost_repo" checkout -q -

  mkdir -p "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2"
  jq -n --arg sha "$side_sha" '{
    schema: "frost-receipt/v1",
    change: "demo-change",
    phase: "E2",
    round: "R1",
    tested_commit: $sha,
    captured_at: "2026-12-07T12:00:00Z",
    host: "aarch64-apple-darwin",
    rustc: "1.99.1",
    gates: [{target: "make check", exit: 0}],
    pending_ci: []
  }' >"$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$side_sha7.json"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"tested_commit $side_sha is not an ancestor of HEAD"* ]]

  # Empty gates array must fail check.
  rm "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$side_sha7.json"
  jq -n --arg sha "$frost_head" '{
    schema: "frost-receipt/v1",
    change: "demo-change",
    phase: "E2",
    round: "R1",
    tested_commit: $sha,
    captured_at: "2026-12-07T12:00:00Z",
    host: "aarch64-apple-darwin",
    rustc: "1.99.1",
    gates: [],
    pending_ci: []
  }' >"$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$frost_sha7.json"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *'invalid frost-receipt/v1 schema or path mismatch'* ]]

  # Misplaced top-level JSON and invalid phase directory name must fail check.
  rm "$frost_repo/openspec/changes/demo-change/evidence/receipts/E2/$frost_sha7.json"
  printf '{}\n' >"$frost_repo/openspec/changes/demo-change/evidence/receipts/stray.json"
  mkdir -p "$frost_repo/openspec/changes/demo-change/evidence/receipts/bogus"
  printf '{}\n' >"$frost_repo/openspec/changes/demo-change/evidence/receipts/bogus/$frost_sha7.json"

  run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *'evidence/receipts/stray.json: misplaced receipt'* ]]
  [[ "$output" == *'invalid phase directory "bogus"'* ]]
}

@test "rejects missing PHASE/ROUND, invalid identifiers, and unknown subcommands" {
  run "$frost_bash" "$frost_script" write --root "$frost_repo" --change demo-change
  [ "$status" -eq 2 ]
  [[ "$output" == *'PHASE and ROUND are required'* ]]

  run "$frost_bash" "$frost_script" write --root "$frost_repo" --change ../escape --phase E1 --round R1
  [ "$status" -eq 2 ]
  [[ "$output" == *'invalid CHANGE'* ]]

  run "$frost_bash" "$frost_script" bogus
  [ "$status" -eq 2 ]
  [[ "$output" == *'unknown subcommand'* ]]

  run "$frost_bash" "$frost_script" check --base-ref '' "$frost_repo"
  [ "$status" -eq 2 ]
  [[ "$output" == *'--base-ref requires a non-empty value'* ]]

  run "$frost_bash" "$frost_script" check --base-ref nonexistent-ref "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *'cannot resolve base ref "nonexistent-ref"'* ]]
}

@test "check --base-ref enforces append-only receipt history across empty base, additions, edits, deletions, and symlinks (H1)" {
  local empty_base="$frost_head"

  # 1. Empty base registry + new receipt passes via both --base-ref and FROST_RECEIPT_BASE_REF.
  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E1 \
    --round R1 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:00:00Z \
    --gate 'make check=0|initial pass'
  [ "$status" -eq 0 ]
  local receipt1_rel="$output"
  local receipt1="$frost_repo/$receipt1_rel"

  git -C "$frost_repo" add "$receipt1_rel"
  git -C "$frost_repo" commit -q -m 'publish E1 receipt'
  local published_base
  published_base=$(git -C "$frost_repo" rev-parse HEAD)

  run "$frost_bash" "$frost_script" check --base-ref "$empty_base" "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 frost-receipt/v1 receipt.' ]

  FROST_RECEIPT_BASE_REF="$empty_base" run "$frost_bash" "$frost_script" check "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 1 frost-receipt/v1 receipt.' ]

  # 2. Existing receipt unchanged + new append-only receipt passes.
  printf 'second\n' >"$frost_repo/second.txt"
  git -C "$frost_repo" add second.txt
  git -C "$frost_repo" commit -q -m 'second change'

  run "$frost_bash" "$frost_script" write \
    --root "$frost_repo" \
    --change demo-change \
    --phase E2 \
    --round R1 \
    --host aarch64-apple-darwin \
    --rustc 1.99.1 \
    --captured-at 2026-12-07T12:05:00Z \
    --gate 'make check=0|second pass'
  [ "$status" -eq 0 ]
  local receipt2_rel="$output"
  git -C "$frost_repo" add "$receipt2_rel"
  git -C "$frost_repo" commit -q -m 'publish E2 receipt'

  run "$frost_bash" "$frost_script" check --base-ref "$published_base" "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 frost-receipt/v1 receipts.' ]

  # 3. Modifying an existing published receipt (even keeping valid schema and SHAs) fails.
  cp "$receipt1" "$BATS_TEST_TMPDIR/receipt1.orig.json"
  jq '.gates[0].summary = "rewritten summary"' "$receipt1" >"$BATS_TEST_TMPDIR/receipt1.mod.json"
  mv "$BATS_TEST_TMPDIR/receipt1.mod.json" "$receipt1"

  run "$frost_bash" "$frost_script" check --base-ref "$published_base" "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"$receipt1_rel: published receipt content modified since ${published_base:0:7} (append-only violation)"* ]]

  # 4. Deleting an existing published receipt fails.
  rm -f -- "$receipt1"
  run "$frost_bash" "$frost_script" check --base-ref "$published_base" "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"$receipt1_rel: published receipt deleted since ${published_base:0:7} (append-only violation)"* ]]

  # 5. Replacing an existing published receipt with a symlink (even to identical bytes) fails.
  cp "$BATS_TEST_TMPDIR/receipt1.orig.json" "$frost_repo/receipt1-copy.json"
  ln -s ../../../../../receipt1-copy.json "$receipt1"
  run "$frost_bash" "$frost_script" check --base-ref "$published_base" "$frost_repo"
  [ "$status" -eq 1 ]
  [[ "$output" == *"$receipt1_rel: published receipt replaced by symlink since ${published_base:0:7} (append-only violation)"* ]]
  [[ "$output" == *"$receipt1_rel: receipt must be a regular file, not a symlink"* ]]

  # Restore original regular file and confirm clean pass again.
  rm -f -- "$receipt1" "$frost_repo/receipt1-copy.json"
  cp "$BATS_TEST_TMPDIR/receipt1.orig.json" "$receipt1"
  run "$frost_bash" "$frost_script" check --base-ref "$published_base" "$frost_repo"
  [ "$status" -eq 0 ]
  [ "$output" = 'Verified 2 frost-receipt/v1 receipts.' ]
}
