#!/usr/bin/env bats

@test ".worktreeinclude selects no ignored files, including .claude/settings.local.json" {
  local repo_root="$BATS_TEST_DIRNAME/../.."
  local fixture="$BATS_TEST_TMPDIR/worktree include repo"
  mkdir -p "$fixture/.claude" "$fixture/target" "$fixture/.frost-kache" "$fixture/.beads"
  cp "$repo_root/.gitignore" "$fixture/.gitignore"
  cp "$repo_root/.worktreeinclude" "$fixture/.worktreeinclude"

  git -C "$fixture" init -q
  git -C "$fixture" config user.name 'Frost Test'
  git -C "$fixture" config user.email 'frost-test@example.invalid'
  git -C "$fixture" add .gitignore .worktreeinclude
  git -C "$fixture" commit -q -m 'init worktree policy fixture'

  # Create benign ignored files that must never be cloned into new worktrees.
  printf '{"marker":"benign"}\n' >"$fixture/.claude/settings.local.json"
  printf 'build\n' >"$fixture/target/artifact"
  printf 'wal\n' >"$fixture/.frost-kache/state"
  printf 'db\n' >"$fixture/.beads/local.db"

  # Confirm .gitignore ignores .claude/settings.local.json without host global excludes.
  run git -C "$fixture" -c core.excludesFile=/dev/null check-ignore -q -- .claude/settings.local.json
  [ "$status" -eq 0 ]

  # .worktreeinclude must match zero ignored files.
  run git -C "$fixture" -c core.excludesFile=/dev/null \
    ls-files --others --ignored --directory --exclude-from=.worktreeinclude
  [ "$status" -eq 0 ]
  [ -z "$output" ]

  # Verify the same query on the live repository checkout selects nothing.
  run git -C "$repo_root" -c core.excludesFile=/dev/null \
    ls-files --others --ignored --directory --exclude-from=.worktreeinclude
  [ "$status" -eq 0 ]
  [ -z "$output" ]

  # When git-coworktree is installed, verify a real linked worktree omits local Claude settings.
  if command -v git-coworktree >/dev/null 2>&1; then
    local wt="$BATS_TEST_TMPDIR/linked-wt"
    run git -C "$fixture" -c core.excludesFile=/dev/null coworktree add "$wt" -b test-wt
    [ "$status" -eq 0 ]
    [ -f "$wt/.git" ]
    [ ! -e "$wt/.claude/settings.local.json" ]
    [ ! -e "$wt/target/artifact" ]
    [ ! -e "$wt/.frost-kache/state" ]
    [ ! -e "$wt/.beads/local.db" ]
  fi
}
