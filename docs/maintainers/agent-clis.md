---
id: FROST-DOC-MAINTAINER-AGENT-CLIS
kind: guide
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-12-09
---

# Agent CLI configuration

This repository is worked on with several agent CLIs. One file holds the rules
for all of them: [agent-rules.md](agent-rules.md), which the root `AGENTS.md`
links to. The files below adapt each CLI to those rules. They restrict or
guide; none of them lets a CLI run more without asking.

For E0–E5 facade and engine changes, every CLI follows the same [verification routing](agent-testing.md).
Report the revision, feature set and gate result. The shared [entry rules](agent-rules.md)
apply the same attribution policy to documentation, code, commits and pull requests.

The table below was checked against each CLI's documentation on 2026-11-14 and
re-verified for `hashline` registration on 2026-11-30. Live CLI inspection
verified `hashline` project loading in Claude Code, Codex, and Copilot CLI;
full interactive sessions in Codex, the Antigravity CLI, Copilot CLI, and
Kimi CLI were not run here. Each CLI loads repository files only after the
user trusts the folder.

## Files

| CLI | File | What it does |
| --- | --- | --- |
| All | `AGENTS.md` | The rules, including preferring `hashline` MCP tools when available. Codex, the Antigravity CLI, Copilot CLI, Kimi CLI, and Claude Code read it |
| Claude Code | `CLAUDE.md` | Imports the rules file, for versions and sessions that do not read `AGENTS.md` |
| Claude Code | `.claude/settings.json` | No attribution lines. Asks before a slow lane, a force-push, a push to `main` or a workflow edit. Refuses `cargo publish` |
| Claude Code, Copilot CLI, Kimi CLI | `.mcp.json` | Registers the `hashline` stdio server ([TOOLS.md](../../TOOLS.md#hashline)) and the read-only `cratesio-mcp` HTTP server ([TOOLS.md](../../TOOLS.md#cratesio-and-docsrs-lookup-cratesio-mcp)) |
| Claude Code | `.claude/agents/mechanical-edit.md` | A subagent on the smallest model for mechanical file edits |
| Claude Code | `.claude/rules/unsafe-boundary.md` | Loads the unsafe rule when a file under `crates/frost-buf/` or inline safety tests is opened |
| Claude Code | `.claude/skills/make-gates/SKILL.md` | `/make-gates`: run the gates for the change |
| Claude Code | `.claude/skills/frost-test-change/SKILL.md`, `.claude/skills/frost-perf-triage/SKILL.md` | Load for test or benchmark work and for a slowdown ([agent-testing.md](agent-testing.md)) |
| Claude Code | `.claude/rules/benchmarks.md` | Loads the benchmark rules when a benchmark file is opened |
| Codex | `.codex/rules/frost.rules` | Asks before a slow lane or a push. Refuses `cargo publish` |
| Codex | `.codex/agents/mechanical-edit.toml` | An agent role with low reasoning effort for mechanical file edits |
| Codex | `.codex/config.toml` | Registers the `hashline` server (with `approval_mode = "approve"` for `read` and `write`) and the read-only `cratesio-mcp` HTTP server (`url`) |
| Codex | `.codex/hooks.json` | Runs a `PreToolUse` shell-tool worktree guard via optional `git-coworktree-hook` when present on `PATH`; silent no-op when absent |
| Antigravity CLI | `.agents/rules/repository.md` | Repeats the critical rules, including preferring `hashline` MCP tools, as an always-on rule |
| Antigravity CLI | `.agents/agents/mechanical-edit/agent.md` | A subagent on the fast model for mechanical file edits |
| Antigravity CLI | `.agents/skills/make-gates/SKILL.md` | `/make-gates`: run the gates for the change |
| Antigravity CLI, Codex | `.agents/skills/frost-test-change/SKILL.md`, `.agents/skills/frost-perf-triage/SKILL.md` | The same two skills. Codex documents `.agents/skills/` as its repository skill folder; not run here |
| Antigravity CLI | `.agents/mcp_config.json` | Registers the `hashline` stdio server (without a `type` key) and the read-only `cratesio-mcp` HTTP server (`serverUrl`) |
| Antigravity CLI | `.agents/hooks.json` | Runs a `PreToolUse` `run_command` worktree guard via optional `git-coworktree-hook` when present on `PATH`; emits `{"decision":"allow"}` when absent |
| Copilot | `.github/copilot-instructions.md` | Points to the rules, instructs agents to prefer `hashline` when available, and says what a review checks first |
| Copilot | `.github/copilot/settings.json` | Copilot CLI adds no `Co-authored-by` trailer |
| Copilot | `.github/instructions/*.instructions.md` | Rules that load for Rust sources, benchmarks and workflow files |
| Copilot | `.github/agents/mechanical-edit.agent.md` | A custom agent limited to reading, searching and editing |

The four `mechanical-edit` files, the two `make-gates` files, the two copies of
each `frost-*` skill, and the two benchmark rule files say the same thing in each
CLI's format. Change them together.

Five rule files record the `12 + 1` workspace roster.
[agent-rules.md](agent-rules.md) holds the full list, including Tier 2
`frost-filter` activated by Phase `E6` task `T61` under
[ADR-0020](../design/adr/0020-exotic-frozen-structures-activation.md) and
dev-only `frost-test-support`. [repository-rules.md](repository-rules.md) and
`.github/instructions/rust.instructions.md` repeat the list.
`.agents/rules/repository.md` and `.github/copilot-instructions.md` refer to it.
All five record that `frost-filter` uses `#![no_std]` with `alloc` and
`#![forbid(unsafe_code)]` and depends only on `frost-core` at runtime.
Update these five files and [CRATES.md](../../CRATES.md) when adding a package.

## What a repository file cannot do

| Item | Where it is set |
| --- | --- |
| Codex `Co-authored-by: Codex` trailer | The user's Codex account settings |
| Codex profiles, model provider and notifications | The user's `~/.codex/config.toml`; Codex drops these keys from a project file |
| Antigravity CLI permissions and default model | The user's `~/.gemini/antigravity-cli/settings.json`; no workspace file is documented |
| Copilot cloud agent attribution and model | Not configurable in a repository file |
| Claude Code cloud sessions: installed tools, network access and the git author | The cloud environment's setup script and settings |
| A hard block on force-pushes or pushes to `main` | Branch protection on GitHub. The rules above ask or advise; a shell can evade them |

## Not installed, and why

- Allow rules that run the fast gates without asking. They widen what a CLI
  may do, so they are the maintainer's choice.
- Hooks for Copilot. Its input and blocking contracts were not verified here,
  and a wrong hook can block every tool call. (`.codex/hooks.json` and
  `.agents/hooks.json` only guard `git worktree` commands via optional
  `git-coworktree-hook` and degrade to a no-op when the binary is absent.)
- `copilot-setup-steps.yml` for the Copilot cloud agent. It adds a workflow,
  and its steps were not verified.
- A session-start hook that installs ShellCheck, shfmt, Bats, cargo-nextest
  and cargo-llvm-cov in Claude Code cloud sessions. The cloud environment's
  setup script is the documented place for that.

## Hash-anchored edits

`hashline` 0.9.26 (installed via `artagon/aitools/hashline`) was verified on
this host on 2026-11-30. A direct `hashline mcp` stdio probe confirmed all
six tools (`read`, `patch`, `write`, `find_block`, `remove_file`,
`rename_file`) described in [TOOLS.md](../../TOOLS.md#hashline).

CLI project-registration verification on 2026-11-30:

- **Claude Code:** verified via `claude mcp list` (`Connected`) after
  approving `hashline` in project `enabledMcpjsonServers` (stored in local
  `.claude/settings.local.json`, which stays gitignored).
- **Codex:** verified via `codex mcp list` and `codex mcp get hashline`
  (`enabled: true`) from `.codex/config.toml` in a trusted project.
- **Copilot CLI:** verified via `copilot mcp list` and
  `copilot mcp get hashline` (`Status: Enabled`, source `.mcp.json`) after
  adding the repository to `trustedFolders` in `~/.copilot/config.json`.
- **Antigravity CLI:** `.agents/mcp_config.json` is valid JSON with no
  `type` key, but `agy mcp list` only reports global
  `~/.gemini/config/mcp_config.json` and workspace loading of
  `.agents/mcp_config.json` was not observed at runtime.
- **Kimi CLI:** `.mcp.json` matches the `mcpServers` `"type": "stdio"`
  schema; `kimi doctor` passed on user config, and live workspace MCP
  loading was not exercised interactively.

The binary must be installed on each machine. A Claude Code cloud session
does not have it unless the cloud environment's setup script installs it.

## Crates.io and docs.rs lookup

On `2026-12-09`, the project-local MCP configurations were extended with the
read-only remote HTTP server `cratesio-mcp` (`joshrotenberg/cratesio-mcp`
`0.7.0`, endpoint `https://cratesio-mcp.fly.dev/`, zero credentials or secrets)
for public `crates.io` and `docs.rs` lookups ([TOOLS.md](../../TOOLS.md#cratesio-and-docsrs-lookup-cratesio-mcp)):

- **Claude Code, Copilot CLI, Kimi CLI (`.mcp.json`):** `"type": "http"` with
  `"url": "https://cratesio-mcp.fly.dev/"`.
- **Codex (`.codex/config.toml`):** `[mcp_servers.cratesio-mcp]` with
  `url = "https://cratesio-mcp.fly.dev/"`.
- **Antigravity CLI (`.agents/mcp_config.json`):** `"serverUrl": "https://cratesio-mcp.fly.dev/"`.

Each CLI asks before enabling a server from a repository configuration file.
The configuration files are validated as syntactically valid JSON/TOML; live
interactive MCP loading of `cratesio-mcp` across all five CLIs is not
automatically verified by `make check`.
