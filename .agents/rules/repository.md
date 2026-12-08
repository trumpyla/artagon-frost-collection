---
trigger: always_on
---

# Repository rules

The rules for this repository are in `docs/maintainers/agent-rules.md`, which
is also the root `AGENTS.md`. Read that file before you change anything. The
points below repeat the ones that must not be missed.

- Build and verify only through the root `Makefile`. Run `make check` before
  review. Do not run `make miri`, `make kani`, `make mutants` or
  `make fuzz-smoke` unless the maintainer asks.
- All unsafe code is in
  `crates/frost-buf/src/` (specifically `crates/frost-buf/src/buf.rs`). Add none
  elsewhere.
- The library packages are the eleven that `docs/maintainers/agent-rules.md`
  lists; `frost-trie`, `frost-mphf`, `frost-integer/succinct`, and
  `frost-interval/lpm` deliver Phase `E5` (`ADR-0020`). Create no other package
  directory. `frost-filter` is reserved for Phase `E6` task `T61` and has no
  directory or placeholder before it.
- Do not push, force-push or publish without the maintainer's explicit
  approval. Never push to `main`.
- Add no agent or tool attribution to commits, pull requests, comments, code
  or documents.
- Report a check you could not run, or that failed, as exactly that.
- When the `hashline` MCP tools (`read`, `patch`, `write`, `find_block`,
  `remove_file`, `rename_file`) are available, prefer `hashline` to read files
  with `LINE:HASH` anchors and apply anchored edits (`patch`) instead of
  repeating large old-text blocks (`TOOLS.md`). Fall back to native read and
  edit tools when `hashline` is absent, and keep all safety and ownership
  boundaries (`crates/frost-buf/src/`, `AGENTS.md`).
