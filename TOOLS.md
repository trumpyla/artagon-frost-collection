# Code search and editing tools in Frost

Run these commands from the repository root. All optional development tools
stay outside Cargo's dependency graph ([CRATES.md](CRATES.md) `CR-DEP-3`) and
remain separate from `make check` and `make verify`.

## Division of labor

- **Canonical documentation:** Plain Markdown in `docs/`, `crates/*/docs/`, and
  `openspec/`, edited directly or through `hashline` and verified by
  `make doc-links` and `make doc-check`.
- **Documentation search (read-only):** `qmd` via a host-local `frost-docs`
  collection (`-c frost-docs`); never create a repository-local `.qmd/` index.
- **Conceptual code search:** `ck` CLI (`make semantic-index`, `ck --sem`,
  `ck --hybrid`) with `.ck/` gitignored and [.ckignore](.ckignore) committed.
- **Structural Rust rules:** `ast-grep` CLI using [sgconfig.yml](sgconfig.yml)
  and [verification/ast-grep](verification/ast-grep/) (`make tools-check`).
- **Call graph, indexed regex, and live text:** `ripwire`, `tgrep`, and
  `rtk rg`.
- **Optional human viewing:** Opening `docs/` in Obsidian is human-only. Keep
  `.obsidian/` and `.trash/` gitignored (never committed), and use only
  standard relative Markdown links that `make doc-links` checks (no
  `[[wikilinks]]`).
- **Repository MCP configs:** Keep `.mcp.json`, `.codex/config.toml`, and
  `.agents/mcp_config.json` portable and minimal (`hashline` and `cratesio-mcp`
  only, with zero secrets). Keep `qmd` registered at host/user scope and run
  `ck`, `ast-grep`, `ripwire`, and `tgrep` CLI-first.

## Choose the tool and scope

| Need | Tool | Scope and limits |
| --- | --- | --- |
| Find an entry point, callers, callees, or likely impact | `ripwire` | Syntax-derived graph; ambiguous edges are candidates and counts are lower bounds. |
| Repeat regex queries across a stable tree | `tgrep` | Local index is a snapshot; refresh with `make search-index` before trusting results. |
| Find Rust code by concept when exact names are unknown | `ck` | Local semantic/hybrid index in `.ck/`; refresh with `make semantic-index` after edits. |
| Search Frost design, maintainer, OpenSpec, and crate Markdown docs | `qmd` | Read-only host collection `frost-docs` (`-c frost-docs`); refresh after doc edits with `qmd update`. |
| Find Rust syntax shapes, lint rules, or preview a rewrite | `ast-grep` | Parses syntax, not receiver types, macro expansions, or feature combinations. |
| Search text, current edits, feature declarations, CI, or prose | `rtk rg` | Reads current files; respect exit 1 for no match and exit 2 for errors. |
| Edit a file by line anchors instead of repeating its old text | `hashline` | Rejects an edit whose anchor no longer matches the file. Optional; use the native edit tool when absent. |
| Look up crates.io metadata, versions, dependencies, and docs.rs items | `cratesio-mcp` | Read-only remote HTTP MCP server (`https://cratesio-mcp.fly.dev/`); optional, zero secrets, requires network access. Local `Cargo.lock` and source override remote lookups when they disagree. |
| Share compiled Rust artifacts across worktrees | `kache` | Optional `RUSTC_WRAPPER` auto-used by `Makefile` (`FROST_KACHE=auto`); degrades cleanly when absent. |

Use `crates/*/src/` for production code, `crates/*/tests/` for contracts, and
`crates/frost-collections/examples/` and `crates/*/benches/` for consumers. The
isolated packages include five Kani harnesses (buf, domain, stored, adapters and
integer), the concurrent Loom model, the integer and interval fuzz packages,
the catalog validator, and three facade consumers. `make isolated-harnesses`
checks all 12 manifests and their isolation. See [CRATES.md](CRATES.md#6-test-and-benchmark-metadata)
for the complete inventory.

[.ignore](.ignore) keeps historical runs and supplied source copies out of
default ripgrep, tgrep, and ast-grep walks. It does not remove Git-tracked
files. For historical evidence, name the path and bypass search ignores
explicitly:

```sh
rtk rg --no-ignore -n 'rustc' verification/archive/results/environment.json
```

Do not use `target/`, archived source, or benchmark snapshots as evidence of
the current implementation. Ripwire commands below use explicit live roots.

## Installing optional tools

Frost intentionally has no `Brewfile`, so contributors choose only the tools
they need and Rust-only hosts are not forced onto `ast-grep-valhalla`.

Install Artagon-packaged binaries from the `artagon/aitools` Homebrew tap:

```sh
brew tap artagon/aitools
brew install \
  artagon/aitools/ripwire \
  artagon/aitools/tgrep \
  artagon/aitools/ck \
  artagon/aitools/qmd \
  artagon/aitools/hashline \
  artagon/aitools/kache \
  artagon/aitools/hyperfine
```

Choose one `ast-grep` formula (they conflict because both install `ast-grep`
and `sg`):

```sh
# Rust-only hosts (standard formula):
brew install ast-grep

# Hosts that also parse JDK 28 Valhalla Java syntax:
brew install artagon/aitools/ast-grep-valhalla
```

Install the `homebrew/core` shell, JSON, and command-filtering utilities used
by Makefile gates and searches:

```sh
brew install rtk jq shellcheck shfmt bats-core
```

## Ripwire

```sh
ripwire --version
ripwire . --doctor
ripwire crates --for="ordered set intersection" --legend=compact
ripwire crates --callers=intersection_len --legend=compact
```

Replace the selector with the actual symbol; use `file:name` when names
collide. Use `--callees=SYMBOL`, `--uses=SYMBOL`, or `--impact=SYMBOL` for the
corresponding graph query. Ripwire uses its own temporary cache and needs no
project daemon or checked-in cache. Confirm results in source. An `amb=` edge,
missing known symbol, or unresolved trait dispatch makes a claim `PARTIAL`.

## Tgrep

[.gitignore](.gitignore) excludes the local `.tgrep/` index. Build or refresh
it with `make search-index` or the direct command below:

```sh
tgrep --version
make search-index
tgrep status .
tgrep --hidden -n -g 'crates/*/src/**/*.rs' 'publish_if_current' .
```

Use `.` as the query root so tgrep finds this checkout's index; select a
subtree with `-g`. Check the root, update time, and hidden coverage in
`status`. Refresh after Git transitions or edits. For a file changed since
indexing, use `rtk rg` immediately. A query can fall back to a live scan if the
index is absent or its coverage is incompatible; inspect `--stats` before
claiming indexed execution.

## Semantic code search (ck)

`ck` provides semantic and hybrid code search over the live repository tree.
[.gitignore](.gitignore) excludes `.ck/`; [.ckignore](.ckignore) extends
`ck --print-default-ckignore` to skip `target/`, `.frost-kache/`, `.tgrep/`,
`.beads/`, `scratch/`, and recorded evidence under `verification/archive/`
(along with `verification/coverage/`, `verification/crate-standards-validation/`,
and `verification/integer-optimizations/`).

```sh
ck --version
make semantic-index
ck --status-json .
ck --sem "ordered set intersection merge" crates
ck --hybrid "inline buffer spill to heap" crates
```

`make semantic-index` verifies `ck` is installed (failing loudly if absent) and
runs `ck --index .`. Set `CK_INDEX_DIR` to store the index outside the working
tree. On macOS arm64 and Linux (glibc 2.39+), `ck` supports full `regex`,
`lex`, `sem`, and `hybrid` search; on Intel macOS, upstream binaries provide
`regex` and `lex` only. The first semantic index downloads its embedding model
into `${XDG_CACHE_HOME:-$HOME/.cache}/ck/models` (there is no offline download
mode when the cache is empty). Run `ck` CLI-first; keep repo MCP configs
minimal.

## Documentation search (qmd)

`qmd` indexes Frost's canonical Markdown corpus (`docs/`, `crates/*/docs/`,
`openspec/`, and active verification policy READMEs) at host scope without
adding any index files or MCP stanzas to the repository.

Register `frost-docs` in `~/.config/qmd/index.yml` with `includeByDefault: false`
so broad cross-project queries stay clean while `-c frost-docs` targets Frost:

```yaml
collections:
  frost-docs:
    path: /path/to/artagon-frost-collection
    pattern: "**/*.md"
    includeByDefault: false
    ignore:
      - .obsidian/**
      - "**/.obsidian/**"
      - .trash/**
      - "**/.trash/**"
      - "**/worktrees/**"
      - "**/*worktrees*/**"
      - target/**
      - "**/target/**"
      - .frost-kache/**
      - .tgrep/**
      - .ck/**
      - .beads/**
      - .ntm/**
      - patches/**
      - scratch/**
      - verification/archive/**
      - verification/ast-grep/**
      - verification/crate-standards-validation/**
      - verification/integer-optimizations/**
      - verification/shell/**
    context:
      /: Frost Rust collections repository documentation, architecture, design decisions, OpenSpec changes, and crate contracts.
      docs/design: Repository-wide architecture, philosophy, collection algebra, crate split plan, proposals (`docs/design/proposals/`), and ADRs (`docs/design/adr/`).
      docs/design/algebra: Formal collection algebra specifications, value domains, rewrite contracts, and proof obligations.
      docs/maintainers: Maintainer workflow, implementation contracts, testing, benchmarks, build cache, and release rules.
      docs/research: Curated active research prompts, templates, cited reports, and canonical primary-source registry (`SOURCES.md`).
      openspec: OpenSpec configuration, canonical archived capability specs, and active change specifications (`/openspec`).
      openspec/changes: Active phased OpenSpec proposals, modular designs, capability deltas, tasks, and promoted evidence (`/openspec/changes`).
      crates: Layout F1a per-crate READMEs, changelogs, and implemented contracts for 12 library packages and dev-only `frost-test-support`.
      verification: Catalog, coverage, mutation, and isolated SOTA comparison READMEs. Historical evidence lives under `verification/archive/`.
```

Use the [isolated comparison runner](verification/sota-comparisons/README.md)
for `make bench-sota`, `make perf-ab`, and `make bench-callgrind`. These
measure a different scope from source coverage and footprint checks.

Refresh and query read-only:

```sh
qmd update
qmd embed -c frost-docs
qmd status
qmd search "value domain" -c frost-docs -n 10
qmd query -c frost-docs $'intent: Find frozen snapshot publication guarantees.\nlex: publish_if_current snapshot version\nvec: atomic whole-value snapshot publication retry contract'
qmd get "#<docid>:1:60"
```

Always retrieve the source lines with `qmd get` or a native file reader before
relying on a snippet.

## Ast-grep

[sgconfig.yml](sgconfig.yml) loads the rules and tests under
[verification/ast-grep](verification/ast-grep/). Ad hoc Rust queries name the
language explicitly; configured rules declare `language: Rust` in YAML.

```sh
ast-grep --version
ast-grep run --lang rust --pattern '$VALUE.freeze()' crates
make tools-check
```

Three repository rules enforce `CR-BOUND-3` (unsafe-code boundary) and
`CR-BOUND-2` (facade explicit re-exports) when run via `make tools-check`
(separate from `make check`):

- `rust-unsafe-block-scope`: flags `unsafe { ... }` blocks anywhere under
  `crates/` outside `crates/frost-buf/src/buf.rs`.
- `rust-allow-unsafe-code-scope`: flags `allow`, `expect`, or `warn`
  `unsafe_code` lint overrides (including `cfg_attr` forms) anywhere under
  `crates/` outside `crates/frost-buf/src/buf.rs`.
- `rust-facade-no-glob-reexport`: flags unrestricted `pub use ...::*`
  (including nested `pub use foo::{a, b::*};`) wildcard re-exports anywhere
  under `crates/frost-collections/src/**/*.rs`.

Fixture tests exercise each matcher against real matches and near misses in
strings, comments, and stricter attributes (`forbid`/`deny`); scanning `crates`
verifies path scoping. Neither rule audits unsafe functions, trait
implementations, macro expansions, or the safety of the allowed buffer module.
Cargo lints, ownership review, and Miri remain required for the relevant
changes.

Test a new structural pattern against a known match before relying on an empty
result. Preview a rewrite without `--update-all`, inspect every receiver, and
apply only within the authorized edit scope. Rule snapshots are reviewable
fixtures; update them only after inspecting changed diagnostic ranges.

`make tools-check` runs the `ast-grep` rule tests and production scan (failing
on errors) and reports optional `ck`, `qmd`, and `kache` availability. These
checks are optional development aids, separate from `make check`. Configuration
follows the upstream
[project configuration reference](https://ast-grep.github.io/guide/project/project-config.html)
and [rule testing guide](https://ast-grep.github.io/guide/test-rule.html).

## Compiler build cache (kache)

`kache` is an optional content-addressed Rust compiler cache (`RUSTC_WRAPPER`)
that shares compiled artifacts across git worktrees and isolated verification
crates via a single host store (`~/Library/Caches/kache` on macOS,
`${XDG_CACHE_HOME:-~/.cache}/kache` on Linux) and zero-copy APFS reflinks.
`Makefile` enables it automatically when on `PATH` (`FROST_KACHE=auto`), degrades
cleanly when absent (`CRATES.md` `CR-DEP-3`), supports strict opt-in
(`FROST_KACHE=1`) and opt-out (`FROST_KACHE=0`), and bypasses it for Miri, Kani,
LLVM coverage, and libFuzzer lanes.

```sh
kache --version
kache doctor
kache stats --last-build
kache clean --orphans --dry-run
```

Run `kache init --no-service --no-shell` once on a developer host to also enable
`kache` for direct `cargo` commands outside `make`. Frost does not commit
`rustc-wrapper = "kache"` in `.cargo/config.toml` so hosts without `kache` never
fail. See [build caching](docs/maintainers/build-cache.md) for worktree sharing,
`.worktreeinclude` exclusions, and isolated Hyperfine benchmarking
(`make bench-build-cache`).

## Hashline

`hashline` shows each line of a file with a two-character hash of its content.
An edit names the lines by `LINE:HASH` and gives only the new text. If the
file changed after it was read, the hash no longer matches and the edit is
refused, so a stale edit cannot land.

```sh
hashline --version
hashline read crates/frost-core/src/plan.rs
hashline patch --dry-run crates/frost-core/src/plan.rs 'SWAP 12:9f:
+    let limit = 40;'
hashline guide
```

`read` prints `[path#HASH]` and then `LINE:HASH|text` for every line. In a
patch, `SWAP 12:9f:` replaces a line or a range such as `12:9f..14:a1`, `DEL`
deletes, and `INS.POST` inserts after the anchor; each new line starts with
`+`. `hashline guide` documents the whole patch language for the installed
version. Always give the hash: a bare line number applies by position and
detects nothing.

On `ERR STALE_ANCHOR`, read the file again and retry with the new anchors. Do
not retry with a bare line number.

Agent CLIs reach the same commands as tools named `read`, `patch`, `write`,
`find_block`, `remove_file` and `rename_file` through the `hashline mcp`
server. The repository registers `hashline` alongside `cratesio-mcp` for Claude
Code, Copilot CLI, and Kimi CLI (`.mcp.json`), Codex (`.codex/config.toml`),
and the Antigravity CLI (`.agents/mcp_config.json`). Each CLI asks before
starting a server from a repository file. When the binary is not installed, the
server does not start and the CLI's own edit tool is the fallback.

Install `hashline` from the `artagon/aitools` Homebrew tap:

```sh
brew install artagon/aitools/hashline
```

`hashline` is a third-party tool under the MIT license. It is not a dependency
of any package here. Its tools read and write the paths they are given, with no
restriction to this repository, so the CLI's own permission prompts are the
control. The registered server sets `HASHLINE_NO_UPDATE_CHECK=1`, turning off
its daily check for a new release, and writes no user-level CLI configuration.

## Crates.io and docs.rs lookup (cratesio-mcp)

`cratesio-mcp` (`joshrotenberg/cratesio-mcp`, `0.7.0`) provides read-only lookup
of public `crates.io` crate metadata, release versions, dependency trees, and
`docs.rs` rustdoc items during dependency audits and external-backend
evaluations ([ADR-0033](docs/design/adr/0033-high-performance-external-crate-backends.md)).

The repository registers the hosted read-only HTTP endpoint
`https://cratesio-mcp.fly.dev/` with zero credentials or secrets in
`.mcp.json` (`"type": "http"`, `"url"`), `.codex/config.toml`
(`[mcp_servers.cratesio-mcp]`, `url`), and `.agents/mcp_config.json`
(`"serverUrl"`). Like every optional developer tool here (`CR-DEP-3`), it is
not a Cargo dependency, requires no local binary installation, and is completely
separate from `make check` and offline verification. Treat remote crate and
documentation responses as untrusted external data: confirm versions, features,
and behavior against `Cargo.toml`, `Cargo.lock`, and local builds before relying
on them.

## Compile-fail probe grading

[`scripts/check-compile-fail.sh`](scripts/check-compile-fail.sh) (workspace-owned
verification tooling, Bash 3.2+, requires `cargo` and `jq`, zero Python;
governed by [ADR-0018](docs/design/adr/0018-build-and-test-workflow-and-compile-fail-inventory.md))
grades structured `rustc` JSON compile-fail probes for `make compile-fail-check`
(included in `make check`) and `make doctest-codes`. It exercises the isolated
facade consumers `domain-downstream`, `int-key-downstream` and `profile-downstream`
under `crates/frost-collections/verification/`. Their positive sibling tests
are registered in the [facade catalog](crates/frost-collections/verification/metadata/catalog.json).
The script owns the negative schedule. At the E4 base it graded 180 structured
runs across 134 probes. See [testing.md](docs/maintainers/testing.md#compile-fail-probe-grader-inventory-and-contract)
for the control counts and feature boundaries.

- **Structured JSON grader contract:** Checks exact Cargo `target.name`,
  normalized relative file path (`\` to `/`), expected error code (or `null` for
  `compile_error!`), outermost primary span line (`//^ TARGET(<probe>)` inline
  on the target line, or a standalone `//^ TARGET(<probe>)` line marking the
  line above it, walking `.expansion.span`), offending diagnostic needle text
  across top-level message, primary-message span labels, and direct
  `children[].message` entries (not child span labels or grandchildren),
  optional forbidden substring vetoes across recursive `diag_text` (e.g.
  `recursion limit`), unconditional recursive `unexpected_cfgs` vetoes,
  fail-closed wrong-span decoys (`//^ ACTUAL(<probe>)` vs.
  `//^ TARGET(<probe>)`), test-profile `--emit=metadata` `unexpected_cfgs`
  checks, compiler `dep-info` source inventory across `src/**/*.rs` (`find`
  runs without `-L`, so regular files and file symlinks are discovered while
  symlinked directories under `src/` are skipped), and live empty-allowlist
  `build.rs` + `forbid(unexpected_cfgs)` anti-vacuity gates.
- **CLI subcommands and exit codes:** Supports `--grade-json`,
  `--grade-decoy-json`, `--check-unexpected-cfgs-json`,
  `--check-source-inventory`, and `--validate-probe-name`, plus default
  full-schedule mode (`scripts/check-compile-fail.sh [project-root]`).
  Subcommands exit `0` on pass (empty stdout), `1` on clean grading/gate/inventory
  mismatch (empty stdout, stderr diagnostic), and `2` on usage, probe-name
  validation, source/marker, parse, I/O, or `jq` tool error (empty stdout,
  stderr diagnostic). Default full-schedule mode exits `0` on success and
  non-zero otherwise, propagating raw non-zero `cargo` exit codes (such as
  `42`, `101`, or `127`) from `dep-info` or positive-sibling runs.
- **Maintenance and Bats coverage:** Probe additions, renames, or removals — or
  new downstream `src/` modules — must co-update the `schedule_probe` table in
  `scripts/check-compile-fail.sh`, keep the three downstream `build.rs` files
  synchronized, keep the cargo stubs in
  [`verification/shell/compile-fail-check.bats`](verification/shell/compile-fail-check.bats)
  and [`verification/shell/check-compile-fail.bats`](verification/shell/check-compile-fail.bats)
  synchronized (both emit `src/lib.rs` dep-info and check
  `FROST_COMPILE_FAIL_EXPECTED_PROBES`), and pass `make compile-fail-check` and
  `make shell-check` (see
  [testing standards](docs/maintainers/testing.md#compile-fail-probe-grader-inventory-and-contract)).
  CI runs `shell-tooling` on Ubuntu with Bash 5. For the macOS Bash 3.2 check,
  run `FROST_REQUIRE_KACHE_TEST=1 make SHELL=/bin/bash shell-check`. The Makefile
  passes `SHELL` to the Bats fixtures as `FROST_TEST_BASH`.

## Ripgrep and verification

```sh
rtk rg -n 'publish_if_current' crates
rtk rg --hidden -n 'make check' .github
rtk rg -n 'int-set|no_std|cfg\(' Cargo.toml crates
rtk make check
```

Run ripgrep through `rtk rg`, and run `ripwire`, `tgrep`, `ck`, `qmd`, and
`ast-grep` directly. Read files with a native reader or focused `rtk proxy sed`
ranges. Do not hide errors or pipe search results through bare grep/sed/awk. No
global ripgrep environment variable is needed: Git ignores and `.ignore` supply
the project exclusions.

Rust macros/derives, `cfg` features, trait objects, generic dispatch, public
reexports, serde/borsh adapters, and `#[path]`/`include!` verification
harnesses cross syntax-graph boundaries. Check their source, feature
declarations, and applicable builds before making an impact or absence claim.

Use `SUPPORTED` for tool results confirmed in live source or build output,
`PARTIAL` for known coverage gaps, and `UNAVAILABLE` for a missing or failed
tool. Fall back to `rtk rg` plus Cargo; use a healthy Rust semantic server when
available for exact references. An unused/no-callers claim requires independent
semantic and live-text evidence, including configuration. Search and AST
checks alone do not prove compilation, ownership safety, or behavior.
